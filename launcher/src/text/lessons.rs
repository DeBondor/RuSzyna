// SPDX-License-Identifier: MPL-2.0
//! The lessons themselves and the signals. The rules are those of the Polish railways, in plain words.

pub(super) const TEXTS: super::Table = &[
    (
        "lesson.first",
        "From a cold engine to the first metre",
        "Od zimnej lokomotywy do pierwszego metra",
    ),
    (
        "lesson.first.about",
        "What to switch on, and in which order",
        "Co włączyć i w jakiej kolejności",
    ),
    (
        "lesson.first.start",
        "An electric locomotive which has stood overnight sleeps: no light, no air, no current. You wake it from the battery up. In most sceneries somebody has done this for you, and you begin at the last steps.",
        "Lokomotywa elektryczna po nocy śpi: nie ma światła, powietrza ani prądu. Budzi się ją od baterii. W większości scenerii ktoś już to zrobił i zaczynasz od ostatnich kroków.",
    ),
    (
        "lesson.first.battery",
        "Switch the battery on. The lamps in the cab light up.",
        "Włącz baterię. W kabinie zapalą się lampki.",
    ),
    (
        "lesson.first.pantograph",
        "Raise a pantograph and wait until the voltmeter shows about 3000 volts.",
        "Podnieś pantograf i poczekaj, aż woltomierz pokaże około 3000 woltów.",
    ),
    (
        "lesson.first.breaker",
        "Close the main breaker. From now on the locomotive has the current of the wire.",
        "Załącz wyłącznik szybki. Od tej chwili lokomotywa ma prąd z sieci.",
    ),
    (
        "lesson.first.converter",
        "Start the converter and the compressor. Wait for the air: the main reservoir should reach seven bar or more.",
        "Włącz przetwornicę i sprężarkę. Poczekaj na powietrze: zbiornik główny powinien mieć co najmniej siedem barów.",
    ),
    (
        "lesson.first.brakes",
        "Release the brakes: five bar in the brake pipe, nothing in the cylinders.",
        "Odhamuj: pięć barów w przewodzie głównym, zero w cylindrach.",
    ),
    (
        "lesson.first.reverser",
        "Set the reverser forward.",
        "Ustaw nawrotnik do przodu.",
    ),
    (
        "lesson.first.power",
        "When the signal allows it, move the controller by one notch and wait. Go on when the current falls.",
        "Gdy semafor pozwala, przesuń nastawnik o jedną pozycję i poczekaj. Następną daj, gdy prąd spadnie.",
    ),
    (
        "lesson.first.remember",
        "Too many notches at once make the wheels slip or throw the main breaker out. A heavy train starts slowly, and that is right.",
        "Zbyt wiele pozycji naraz to poślizg kół albo wybity wyłącznik szybki. Ciężki pociąg rusza powoli i tak ma być.",
    ),
    ("lesson.signals", "What the signals say", "Co mówią semafory"),
    (
        "lesson.signals.about",
        "Seven signals you will meet on every line",
        "Siedem sygnałów, które spotkasz na każdej linii",
    ),
    (
        "lesson.signals.start",
        "A Polish signal says two things at once: how fast you may go past it, and what waits at the next one. The upper lamps speak of the next signal, an orange lamp below speaks of this one.",
        "Polski semafor mówi dwie rzeczy naraz: jak szybko wolno go minąć i co czeka przy następnym. Górne światła mówią o następnym semaforze, dolne pomarańczowe o tym.",
    ),
    ("signal.s1", "S1, stop", "S1, stój"),
    (
        "signal.s1.text",
        "Stop before the signal and wait.",
        "Zatrzymaj się przed semaforem i czekaj.",
    ),
    ("signal.s2", "S2, clear", "S2, wolna droga"),
    (
        "signal.s2.text",
        "Go at the speed the line allows.",
        "Jedź z największą dozwoloną prędkością.",
    ),
    ("signal.s3", "S3, 100 at the next one", "S3, przy następnym 100"),
    (
        "signal.s3.text",
        "Go as the line allows. Past the next signal at most 100 km/h.",
        "Jedź z największą dozwoloną prędkością. Następny semafor miń z prędkością do 100 km/h.",
    ),
    (
        "signal.s4",
        "S4, 40 or 60 at the next one",
        "S4, przy następnym 40 lub 60",
    ),
    (
        "signal.s4.text",
        "Slow down in time: past the next signal at most 40 or 60 km/h.",
        "Zwolnij zawczasu: następny semafor miń z prędkością do 40 lub 60 km/h.",
    ),
    (
        "signal.s5",
        "S5, the next one says stop",
        "S5, następny wskazuje stój",
    ),
    (
        "signal.s5.text",
        "Begin to brake, so that you can stand before the next signal.",
        "Zacznij hamować tak, żeby stanąć przed następnym semaforem.",
    ),
    (
        "signal.s10",
        "S10, 40 and then clear",
        "S10, 40, a dalej wolna droga",
    ),
    (
        "signal.s10.text",
        "At most 40 km/h past this signal and over the points, then as the line allows.",
        "Do 40 km/h od tego semafora przez rozjazdy, potem z największą dozwoloną prędkością.",
    ),
    (
        "signal.s13",
        "S13, 40 and then stop",
        "S13, 40, a następny wskazuje stój",
    ),
    (
        "signal.s13.text",
        "At most 40 km/h over the points, and the next signal says stop.",
        "Do 40 km/h przez rozjazdy, a następny semafor wskazuje stój.",
    ),
    (
        "lesson.signals.speed",
        "A lowered speed holds until the last vehicle has left the points, not only the locomotive.",
        "Zmniejszona prędkość obowiązuje, dopóki ostatni pojazd nie zjedzie z rozjazdów, a nie tylko lokomotywa.",
    ),
    (
        "lesson.signals.remember",
        "When you can't tell what a signal shows, or it is dark, treat it as stop.",
        "Gdy nie wiesz, co pokazuje semafor, albo jest ciemny, traktuj go jak sygnał stój.",
    ),
    ("lesson.brakes", "Braking a train", "Hamowanie pociągu"),
    (
        "lesson.brakes.about",
        "Air, patience, and stopping where you want to",
        "Powietrze, cierpliwość i zatrzymanie tam, gdzie chcesz",
    ),
    (
        "lesson.brakes.start",
        "The train is braked by letting air out. A pipe runs through all vehicles; while there are five bar in it, the brakes are released. Less pressure means more brake.",
        "Pociąg hamuje się, wypuszczając powietrze. Przez wszystkie pojazdy biegnie przewód; gdy ma pięć barów, hamulce są odpuszczone. Mniejsze ciśnienie to mocniejsze hamowanie.",
    ),
    (
        "lesson.brakes.pipe",
        "The first step lowers the pipe by about half a bar. Full service braking is about one and a half bar. In a long goods train it takes many seconds until the last wagon brakes.",
        "Pierwszy stopień to obniżenie o około pół bara. Pełne hamowanie służbowe to około półtora bara. W długim składzie towarowym ostatni wagon zacznie hamować dopiero po wielu sekundach.",
    ),
    (
        "lesson.brakes.early",
        "Begin early and gently. From 100 km/h a passenger train needs several hundred metres, a goods train far more.",
        "Zacznij wcześnie i łagodnie. Pociąg osobowy ze 100 km/h potrzebuje kilkuset metrów, towarowy znacznie więcej.",
    ),
    (
        "lesson.brakes.hold",
        "Hold the brake and watch the speed. Add a little when it falls too slowly.",
        "Trzymaj hamulec i patrz na prędkość. Dołóż trochę, jeśli spada zbyt wolno.",
    ),
    (
        "lesson.brakes.release",
        "Release a little before you stand, and the train stops without a jerk.",
        "Popuść tuż przed zatrzymaniem, a pociąg stanie bez szarpnięcia.",
    ),
    (
        "lesson.brakes.stop",
        "When you stand, brake again, so that the train doesn't roll away.",
        "Gdy stoisz, zahamuj ponownie, żeby pociąg się nie stoczył.",
    ),
    (
        "lesson.brakes.remember",
        "After a release the reservoirs need time to fill. Whoever brakes and releases many times in a row has no brake in the end.",
        "Po odhamowaniu zbiorniki muszą się napełnić. Kto wiele razy z rzędu hamuje i luzuje, na końcu nie ma czym hamować.",
    ),
    ("lesson.vigilance", "The vigilance device", "Czuwak i SHP"),
    (
        "lesson.vigilance.about",
        "The lamp which asks whether you are awake",
        "Lampka, która pyta, czy nie śpisz",
    ),
    (
        "lesson.vigilance.start",
        "When the train moves, a lamp comes on every minute or so. Press the button. When you don't, a buzzer sounds, and a moment later the train brakes by itself.",
        "Gdy pociąg jedzie, mniej więcej co minutę zapala się lampka czuwaka. Naciśnij przycisk. Jeśli tego nie zrobisz, odezwie się buczek, a chwilę później pociąg zahamuje sam.",
    ),
    (
        "lesson.vigilance.magnet",
        "Magnets in the track do the same some 200 metres before signals: the lamp SHP asks you to show that you have seen the signal.",
        "To samo robią magnesy w torze, około 200 metrów przed semaforami: lampka SHP prosi o potwierdzenie, że widzisz sygnał.",
    ),
    (
        "lesson.vigilance.remember",
        "Look at the signal first and press then. The button only says that you are awake, not that the way is clear.",
        "Najpierw spójrz na semafor, potem naciśnij. Przycisk mówi tylko, że czuwasz, a nie że droga jest wolna.",
    ),
    ("lesson.timetable", "Reading the timetable", "Jak czytać rozkład"),
    (
        "lesson.timetable.about",
        "Kilometres, speeds and minutes in one table",
        "Kilometry, prędkości i minuty w jednej tabeli",
    ),
    (
        "lesson.timetable.start",
        "The driver has a table with all stations of the way, from the top to the bottom. It is read beside the window, in motion, so it is short.",
        "Maszynista ma tabelę ze wszystkimi posterunkami na trasie, od góry do dołu. Czyta się ją w ruchu, więc jest krótka.",
    ),
    (
        "lesson.timetable.km",
        "The kilometre of the line. The posts beside the track have the same numbers.",
        "Kilometr linii. Te same liczby mają słupki przy torze.",
    ),
    (
        "lesson.timetable.speed",
        "The highest speed up to the next line of the table. Signals can lower it, never raise it.",
        "Największa prędkość do następnego wiersza. Semafor może ją obniżyć, nigdy podnieść.",
    ),
    (
        "lesson.timetable.times",
        "Arrival above, departure below. A station with one time is passed without a stop.",
        "Przyjazd u góry, odjazd u dołu. Stację z jedną godziną mija się bez postoju.",
    ),
    (
        "lesson.timetable.early",
        "Never leave a stop before its time, even when everybody is on board.",
        "Nigdy nie odjeżdżaj przed czasem, nawet gdy wszyscy już wsiedli.",
    ),
    (
        "lesson.timetable.remember",
        "A minute late with a calm brake is better than a train which stands behind the platform.",
        "Lepiej minuta opóźnienia i spokojne hamowanie niż pociąg za peronem.",
    ),
    ("lesson.passengers", "At the platform", "Przy peronie"),
    (
        "lesson.passengers.about",
        "Doors, passengers and the departure",
        "Drzwi, pasażerowie i odjazd",
    ),
    (
        "lesson.passengers.start",
        "A stop has a sign at the platform, the W4: that is where the front of the train stands. The doors open on the side of the platform, never on the other.",
        "Przy peronie stoi wskaźnik W4: tam ma stanąć czoło pociągu. Drzwi otwierasz od strony peronu, nigdy po drugiej.",
    ),
    (
        "lesson.passengers.stop",
        "Stop at the sign and keep the brake on.",
        "Zatrzymaj się przy wskaźniku i trzymaj hamulec.",
    ),
    (
        "lesson.passengers.open",
        "Release the doors on the side of the platform.",
        "Odblokuj drzwi od strony peronu.",
    ),
    (
        "lesson.passengers.close",
        "Announce the departure and close the doors. Wait until the lamp of the doors goes out.",
        "Podaj sygnał odjazdu i zamknij drzwi. Poczekaj, aż zgaśnie lampka drzwi.",
    ),
    (
        "lesson.passengers.go",
        "Look at the signal once more, release the brake and go gently.",
        "Jeszcze raz spójrz na semafor, odhamuj i rusz łagodnie.",
    ),
    (
        "lesson.passengers.remember",
        "Passengers stand. What is a small jerk for you throws them off their feet.",
        "Pasażerowie stoją. Szarpnięcie, które Ty ledwo czujesz, ich przewraca.",
    ),
    ("lesson.shunting", "Shunting and coupling", "Manewry i sprzęganie"),
    (
        "lesson.shunting.about",
        "Blue, white, and the last metre",
        "Niebieskie, białe i ostatni metr",
    ),
    (
        "lesson.shunting.start",
        "Moves within a station have signals of their own. They hold for shunting only, not for a train on its way.",
        "Jazdy manewrowe na stacji mają własne sygnały. Dotyczą tylko manewrów, a nie pociągu w drodze.",
    ),
    ("signal.ms1", "Ms1, no shunting", "Ms1, manewry zabronione"),
    (
        "signal.ms1.text",
        "Shunting past this signal is forbidden.",
        "Jazda manewrowa za ten sygnał jest zabroniona.",
    ),
    ("signal.ms2", "Ms2, shunting allowed", "Ms2, manewry dozwolone"),
    (
        "signal.ms2.text",
        "You may shunt past this signal, on sight.",
        "Wolno minąć sygnał jazdą manewrową, na widoczność.",
    ),
    ("signal.sz", "Sz, the substitute signal", "Sz, sygnał zastępczy"),
    (
        "signal.sz.text",
        "The signal is out of order, yet you may pass it at 40 km/h at most, ready to stop.",
        "Semafor jest niesprawny, ale wolno go minąć z prędkością do 40 km/h, w gotowości do zatrzymania.",
    ),
    (
        "lesson.shunting.approach",
        "Come to the vehicle at walking pace, the last metres slower still.",
        "Podjedź do pojazdu wolno jak pieszy, a ostatnie metry jeszcze wolniej.",
    ),
    (
        "lesson.shunting.couple",
        "Press the buffers together lightly, stand, brake, and couple.",
        "Lekko dociśnij zderzaki, stań, zahamuj i sprzęgnij.",
    ),
    (
        "lesson.shunting.pipe",
        "Couple the brake pipe as well. Without it the new vehicle doesn't brake.",
        "Połącz też przewód hamulcowy. Bez niego nowy pojazd nie hamuje.",
    ),
    (
        "lesson.shunting.test",
        "Brake once before you leave, and see that the brakes of the last vehicle work.",
        "Przed odjazdem zahamuj na próbę i sprawdź, czy działa hamulec ostatniego pojazdu.",
    ),
    (
        "lesson.shunting.remember",
        "Faster than 5 km/h isn't coupling but a collision, and your log will say so.",
        "Powyżej 5 km/h to już nie sprzęganie, tylko zderzenie, i tak zapisze to dziennik.",
    ),
    ("lesson.together", "Driving with others", "Jazda z innymi"),
    (
        "lesson.together.about",
        "One line, several people, one radio",
        "Jedna linia, kilka osób, jedno radio",
    ),
    (
        "lesson.together.start",
        "In a session everybody sees the same trains, the same weather and the same signals. The host gives the roles: one drives, another sets the routes, a third couples the wagons.",
        "W sesji wszyscy widzą te same pociągi, tę samą pogodę i te same semafory. Gospodarz rozdaje role: ktoś prowadzi, ktoś układa przebiegi, ktoś sprzęga wagony.",
    ),
    (
        "lesson.together.radio",
        "You talk over the radio of the train, so only who has the same channel hears you. Say first whom you call, then who you are, then what you want.",
        "Rozmawiacie przez radio pociągowe, więc słyszy Cię tylko ten, kto ma ten sam kanał. Najpierw powiedz, kogo wołasz, potem kim jesteś, a na końcu o co chodzi.",
    ),
    (
        "lesson.together.remember",
        "A train of somebody else is taken over only when they agree. Ask over the radio.",
        "Cudzy pociąg przejmuje się tylko za zgodą. Zapytaj przez radio.",
    ),
];
