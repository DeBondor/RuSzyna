// SPDX-License-Identifier: MPL-2.0
//! What each kind of fault is called and what to do about it, in both languages.

use super::Pair;
use crate::fault::Kind;

/// Of each kind the title and the advice.
pub(super) const KINDS: &[(Kind, Pair, Pair)] = &[
    (
        Kind::MissingModel,
        ("The model \"{target}\" isn't there", "Brak modelu „{target}”"),
        (
            "Add the .e3d or .t3d file, or correct the name. Names of scenery models are looked for in models/, those of vehicles in the folder of the vehicle.",
            "Dodaj plik .e3d lub .t3d albo popraw nazwę. Modele scenerii są szukane w models/, a modele pojazdów w folderze pojazdu.",
        ),
    ),
    (
        Kind::MissingTexture,
        (
            "There is no texture or material \"{target}\"",
            "Brak tekstury lub materiału „{target}”",
        ),
        (
            "Add the texture or the .mat file, or correct the name. They are looked for in the folder of the vehicle, by the name alone and in textures/.",
            "Dodaj teksturę lub plik .mat albo popraw nazwę. Są szukane w folderze pojazdu, pod samą nazwą i w textures/.",
        ),
    ),
    (
        Kind::MissingSound,
        ("The sound \"{target}\" isn't there", "Brak dźwięku „{target}”"),
        (
            "Add the sound (.ogg, .flac, .wav, .opus or .mp3), or correct the name. It is looked for in the folder of the vehicle and in sounds/.",
            "Dodaj dźwięk (.ogg, .flac, .wav, .opus lub .mp3) albo popraw nazwę. Jest szukany w folderze pojazdu i w sounds/.",
        ),
    ),
    (
        Kind::MissingScript,
        ("The script \"{target}\" isn't there", "Brak skryptu „{target}”"),
        (
            "Add the script, or correct its name; the screen stays dark without it.",
            "Dodaj skrypt albo popraw jego nazwę; bez niego ekran pozostanie ciemny.",
        ),
    ),
    (
        Kind::MissingInclude,
        (
            "The included file \"{target}\" isn't there",
            "Brak dołączanego pliku „{target}”",
        ),
        (
            "Add the file, or correct its name. The name counts from the folder of the scenery or of the vehicle.",
            "Dodaj plik albo popraw jego nazwę. Nazwa jest liczona od folderu scenerii lub pojazdu.",
        ),
    ),
    (
        Kind::MissingVehicle,
        ("There is no vehicle \"{target}\"", "Brak pojazdu „{target}”"),
        (
            "Install the vehicle, or take another one: the scenery starts without it. The game looks for dynamic/{target}.fiz.",
            "Zainstaluj pojazd albo wybierz inny: sceneria uruchomi się bez niego. Gra szuka pliku dynamic/{target}.fiz.",
        ),
    ),
    (
        Kind::MissingAppearance,
        (
            "The vehicle \"{target}\" has no .mmd file",
            "Pojazd „{target}” nie ma pliku .mmd",
        ),
        (
            "Add the .mmd file of the same name; without it the vehicle can't be seen or heard.",
            "Dodaj plik .mmd o tej samej nazwie; bez niego pojazdu nie widać ani nie słychać.",
        ),
    ),
    (
        Kind::MissingSkin,
        ("There is no skin \"{target}\"", "Brak malowania „{target}”"),
        (
            "Add the texture or the .mat file in the folder of the vehicle, or correct the name.",
            "Dodaj teksturę lub plik .mat w folderze pojazdu albo popraw nazwę.",
        ),
    ),
    (
        Kind::MissingTimetable,
        (
            "The timetable \"{target}\" isn't there",
            "Brak rozkładu jazdy „{target}”",
        ),
        (
            "Add the .txt file in scenery/, or write none if the train has no timetable.",
            "Dodaj plik .txt w scenery/ albo wpisz none, jeśli pociąg nie ma rozkładu.",
        ),
    ),
    (
        Kind::MissingProfile,
        (
            "The profile of the rails \"{target}\" isn't there",
            "Brak profilu szyn „{target}”",
        ),
        (
            "Add models/tory/railprofile_{target}.txt, or correct the name; the usual profile takes its place.",
            "Dodaj models/tory/railprofile_{target}.txt albo popraw nazwę; zastępuje go zwykły profil.",
        ),
    ),
    (
        Kind::MissingTerrain,
        ("The terrain \"{target}\" isn't there", "Brak terenu „{target}”"),
        (
            "Add the file of the terrain, or take the directive out.",
            "Dodaj plik terenu albo usuń dyrektywę.",
        ),
    ),
    (
        Kind::MissingAnimation,
        (
            "The animation \"{target}\" isn't there",
            "Brak animacji „{target}”",
        ),
        (
            "Add the .vmd file in models/, or correct the name.",
            "Dodaj plik .vmd w models/ albo popraw nazwę.",
        ),
    ),
    (
        Kind::MissingPicture,
        (
            "The picture \"{target}\" isn't there",
            "Brak miniatury „{target}”",
        ),
        (
            "Only the launcher shows it. Add the picture, or take its name out.",
            "Pokazuje ją tylko program startowy. Dodaj obrazek albo usuń jego nazwę.",
        ),
    ),
    (
        Kind::MissingDocument,
        (
            "The document \"{target}\" isn't there",
            "Brak dokumentu „{target}”",
        ),
        (
            "Add the document, or take the line with //$f out.",
            "Dodaj dokument albo usuń wiersz z //$f.",
        ),
    ),
    (
        Kind::MissingShader,
        ("There is no shader \"{target}\"", "Brak shadera „{target}”"),
        (
            "Correct the name of the shader, or leave it out: the usual one is chosen by the textures.",
            "Popraw nazwę shadera albo ją usuń: zwykły zostanie dobrany do tekstur.",
        ),
    ),
    (
        Kind::MissingSubmodel,
        (
            "There is no submodel \"{target}\" in the model",
            "W modelu brak submodelu „{target}”",
        ),
        (
            "Correct the name, or take the entry out. The control or the lamp can't be seen in the cab.",
            "Popraw nazwę albo usuń wpis. Tego elementu lub lampki nie widać w kabinie.",
        ),
    ),
    (
        Kind::MissingTrack,
        ("There is no track \"{target}\"", "Brak toru „{target}”"),
        (
            "Correct the name of the track. A vehicle without its track is left out, an event without it is off.",
            "Popraw nazwę toru. Pojazd bez toru jest pomijany, a zdarzenie bez toru wyłączane.",
        ),
    ),
    (
        Kind::MissingEvent,
        ("There is no event \"{target}\"", "Brak zdarzenia „{target}”"),
        (
            "Correct the name, or add the event. Nothing happens in this place.",
            "Popraw nazwę albo dodaj zdarzenie. W tym miejscu nic się nie dzieje.",
        ),
    ),
    (
        Kind::MissingCell,
        (
            "There is no memory cell \"{target}\"",
            "Brak komórki pamięci „{target}”",
        ),
        (
            "Correct the name, or add the node of the memory cell. The event is off without it.",
            "Popraw nazwę albo dodaj komórkę pamięci. Bez niej zdarzenie jest wyłączone.",
        ),
    ),
    (
        Kind::MissingModelNode,
        (
            "There is no model named \"{target}\" in the scenery",
            "W scenerii brak modelu o nazwie „{target}”",
        ),
        (
            "Correct the name in the event, or name the model. The event is off without it.",
            "Popraw nazwę w zdarzeniu albo nazwij model. Bez niego zdarzenie jest wyłączone.",
        ),
    ),
    (
        Kind::MissingSoundNode,
        (
            "There is no sound named \"{target}\" in the scenery",
            "W scenerii brak dźwięku o nazwie „{target}”",
        ),
        (
            "Correct the name in the event, or add the sound. The event is off without it.",
            "Popraw nazwę w zdarzeniu albo dodaj dźwięk. Bez niego zdarzenie jest wyłączone.",
        ),
    ),
    (
        Kind::MissingPowerSource,
        (
            "There is no power source \"{target}\"",
            "Brak źródła zasilania „{target}”",
        ),
        (
            "Correct the name, or add the node tractionpowersource. The line may have no voltage.",
            "Popraw nazwę albo dodaj tractionpowersource. Sieć może nie mieć napięcia.",
        ),
    ),
    (
        Kind::MissingWire,
        (
            "There is no span of the overhead line \"{target}\"",
            "Brak przęsła sieci trakcyjnej „{target}”",
        ),
        (
            "Correct the name after \"parallel\", or take it out.",
            "Popraw nazwę po „parallel” albo ją usuń.",
        ),
    ),
    (
        Kind::MissingNode,
        (
            "There is nothing named \"{target}\"",
            "Nie ma niczego o nazwie „{target}”",
        ),
        (
            "Correct the name in the event: it is to be that of a model, a track or a span of the overhead line.",
            "Popraw nazwę w zdarzeniu: ma to być nazwa modelu, toru lub przęsła sieci.",
        ),
    ),
    (
        Kind::BrokenModel,
        (
            "The model can't be read: {target}",
            "Nie można odczytać modelu: {target}",
        ),
        (
            "The file is damaged or made by another program. Export it again, or put the original back.",
            "Plik jest uszkodzony lub pochodzi z innego programu. Wyeksportuj go ponownie albo przywróć oryginał.",
        ),
    ),
    (
        Kind::BrokenTexture,
        (
            "The texture can't be read: {target}",
            "Nie można odczytać tekstury: {target}",
        ),
        (
            "Open it in a graphics program and save it anew, best as .dds.",
            "Otwórz ją w programie graficznym i zapisz ponownie, najlepiej jako .dds.",
        ),
    ),
    (
        Kind::OddTexture,
        (
            "Something is odd about the texture: {target}",
            "Coś jest nie tak z teksturą: {target}",
        ),
        (
            "It works, but saving it anew with all its mip levels makes it right.",
            "Działa, ale ponowny zapis z kompletem mipmap to naprawi.",
        ),
    ),
    (
        Kind::UnsupportedTexture,
        (
            "RuSzyna doesn't read textures of this kind: {target}",
            "RuSzyna nie czyta tekstur tego rodzaju: {target}",
        ),
        ("Save the texture as .dds.", "Zapisz teksturę jako .dds."),
    ),
    (
        Kind::EmptyMaterial,
        ("The material is empty", "Materiał jest pusty"),
        (
            "Name a texture in it (texture_diffuse: name), or delete the file so that the texture of the same name is used.",
            "Podaj w nim teksturę (texture_diffuse: nazwa) albo usuń plik, żeby użyta była tekstura o tej samej nazwie.",
        ),
    ),
    (
        Kind::BrokenTimetable,
        (
            "The timetable can't be read to its end: {target}",
            "Nie można odczytać całego rozkładu: {target}",
        ),
        (
            "Compare the table with one which works: the frame, the rows of the stops and the bottom line have to be there.",
            "Porównaj tabelę z działającą: musi mieć ramkę, wiersze przystanków i dolną linię.",
        ),
    ),
    (
        Kind::Unreadable,
        (
            "The file can't be read: {target}",
            "Nie można odczytać pliku: {target}",
        ),
        (
            "Check whether another program holds the file and whether the disk is sound.",
            "Sprawdź, czy pliku nie blokuje inny program i czy dysk jest sprawny.",
        ),
    ),
    (
        Kind::HiddenFile,
        (
            "The game can't see the file: {target}",
            "Gra nie widzi pliku: {target}",
        ),
        ("Rename or remove the file.", "Zmień nazwę pliku albo go usuń."),
    ),
    (
        Kind::Text,
        ("{target}", "{target}"),
        (
            "Compare this line with that of a similar file which works.",
            "Porównaj ten wiersz z podobnym, działającym plikiem.",
        ),
    ),
    (
        Kind::Package,
        ("{target}", "{target}"),
        (
            "Pack only the folders of the game (dynamic, scenery, models, textures, sounds...) with the files of the add-on.",
            "Spakuj tylko foldery gry (dynamic, scenery, models, textures, sounds...) z plikami dodatku.",
        ),
    ),
    (
        Kind::RepeatedEvent,
        (
            "There is more than one event \"{target}\"",
            "Jest więcej niż jedno zdarzenie „{target}”",
        ),
        (
            "Rename one of them. Often the same file is included twice with the same name.",
            "Zmień nazwę jednego z nich. Często to ten sam plik dołączony dwa razy pod jedną nazwą.",
        ),
    ),
    (
        Kind::RepeatedName,
        (
            "The name \"{target}\" is used more than once",
            "Nazwa „{target}” jest użyta więcej niż raz",
        ),
        (
            "Rename one of them: events and other files find only the last. \
             Often the same file is included twice with the same name.",
            "Zmień jedną z nazw: zdarzenia i inne pliki znajdują tylko ostatni obiekt. \
             Często to ten sam plik dołączony dwa razy pod jedną nazwą.",
        ),
    ),
    (
        Kind::ComparisonOff,
        (
            "The event \"{target}\" compares a memory cell which isn't there",
            "Zdarzenie „{target}” porównuje komórkę pamięci, której nie ma",
        ),
        (
            "Correct the name of the memory cell, or add it.",
            "Popraw nazwę komórki pamięci albo ją dodaj.",
        ),
    ),
    (
        Kind::IdleTrackTest,
        (
            "The event \"{target}\" tests no track, so its test always passes",
            "Zdarzenie „{target}” nie sprawdza żadnego toru, więc warunek jest zawsze spełniony",
        ),
        (
            "Put the name of the track to test in the place of the target of the event.",
            "W miejscu celu zdarzenia wpisz nazwę sprawdzanego toru.",
        ),
    ),
    (
        Kind::SectionLoop,
        (
            "The section \"{target}\" would be inside of itself",
            "Odcinek „{target}” zawierałby sam siebie",
        ),
        (
            "Take it out of one of the areas.",
            "Usuń go z jednego z obszarów.",
        ),
    ),
    (
        Kind::OutsideWorld,
        ("{target} is outside of the world", "{target} jest poza światem"),
        (
            "Check its place and the origin around it.",
            "Sprawdź położenie i otaczające je origin.",
        ),
    ),
    (
        Kind::TrackTooFast,
        (
            "The speed limit of the track \"{target}\" is too high for its curve",
            "Ograniczenie prędkości toru „{target}” jest za wysokie dla jego łuku",
        ),
        (
            "Lower the limit (velocity) below the speed which is told, or make the curve wider or raise its cant. At this limit vehicles leave the rails.",
            "Obniż ograniczenie (velocity) poniżej podanej prędkości albo złagodź łuk lub zwiększ przechyłkę. Przy takim ograniczeniu pojazdy się wykolejają.",
        ),
    ),
    (
        Kind::CantOnStraight,
        (
            "The straight track \"{target}\" leans to one side along all of it",
            "Prosty tor „{target}” jest przechylony na całej długości",
        ),
        (
            "Set the cant at both ends to 0, or at one of them if the track leads into a curve. If it is meant to be a curve, give it control points.",
            "Ustaw przechyłkę 0 na obu końcach, a na torze prowadzącym do łuku na jednym z nich. Jeśli to ma być łuk, podaj punkty kontrolne.",
        ),
    ),
    (
        Kind::CantTooHigh,
        (
            "The cant of the track \"{target}\" is too high",
            "Przechyłka toru „{target}” jest za duża",
        ),
        (
            "Lower the cant; the rules allow 150 mm. A train which stands here may fall over.",
            "Zmniejsz przechyłkę; przepisy dopuszczają 150 mm. Pociąg, który tu stanie, może się przewrócić.",
        ),
    ),
    (
        Kind::TightCurve,
        (
            "The curve of the track \"{target}\" is very tight for its speed limit",
            "Łuk toru „{target}” jest bardzo ciasny jak na jego ograniczenie prędkości",
        ),
        (
            "Check the control points and the radius: only trams and narrow gauges have such curves. If it is right, lower the limit to 40 km/h or less.",
            "Sprawdź punkty kontrolne i promień: takie łuki mają tylko tramwaje i koleje wąskotorowe. Jeśli są poprawne, obniż ograniczenie do 40 km/h lub mniej.",
        ),
    ),
    (
        Kind::TrackUneven,
        (
            "The unevenness of the track \"{target}\" is out of range",
            "Nierówność toru „{target}” jest poza zakresem",
        ),
        (
            "The values are millimetres. Even the poorest track has less than 30, and less than 25 between its rails (cross).",
            "Wartości są w milimetrach. Nawet najgorszy tor ma poniżej 30, a między szynami (cross) poniżej 25.",
        ),
    ),
    (
        Kind::BrokenJoint,
        (
            "The track \"{target}\" doesn't quite reach the next one",
            "Tor „{target}” nie dochodzi do sąsiedniego",
        ),
        (
            "Give both ends the same coordinates. The game joins ends which are at most 2 cm apart along each axis; here a train runs off the rails.",
            "Wpisz na obu końcach te same współrzędne. Gra łączy końce odległe najwyżej o 2 cm wzdłuż każdej osi; tutaj pociąg wypada z szyn.",
        ),
    ),
    (
        Kind::TrackKink,
        (
            "The track \"{target}\" meets the next one at a kink",
            "Tor „{target}” łączy się z sąsiednim pod załamaniem",
        ),
        (
            "Align the control vectors of both tracks at the joint so their directions match; a sharp kink throws vehicles sideways.",
            "Wyrównaj wektory kontrolne obu torów na styku, żeby ich kierunki się zgadzały; ostre załamanie szarpie pojazdami na boki.",
        ),
    ),
    (
        Kind::GradeJump,
        (
            "The gradient of the track \"{target}\" jumps at the joint",
            "Pochylenie toru „{target}” gwałtownie zmienia się na styku",
        ),
        (
            "Round the change of slope with a vertical curve or adjust the end heights and control points so the grades match.",
            "Złagodź zmianę pochylenia łukiem pionowym albo popraw wysokości końców i punkty kontrolne, żeby spadki pasowały do siebie.",
        ),
    ),
    (
        Kind::CantJump,
        (
            "The cant of the track \"{target}\" jumps without a ramp",
            "Przechyłka toru „{target}” zmienia się skokowo bez rampy",
        ),
        (
            "Match the cant at both sides of the joint and introduce it gradually along a transition track before the curve.",
            "Wyrównaj przechyłkę po obu stronach styku i wprowadź ją stopniowo na torze przejściowym przed łukiem.",
        ),
    ),
    (
        Kind::VehicleFoul,
        (
            "The vehicle \"{target}\" stands foul of a switch at the start",
            "Pojazd „{target}” stoi w skrajni zwrotnicy na starcie",
        ),
        (
            "Move the trainset further along the track, past the fouling point (W17), so trains on the other way of the switch can pass clear.",
            "Przesuń skład dalej po torze, za ukres (W17), żeby pociągi na drugim kierunku zwrotnicy mogły przejechać bez kolizji.",
        ),
    ),
    (
        Kind::CurveWithoutLimit,
        (
            "The curve of the track \"{target}\" has no speed limit",
            "Łuk toru „{target}” nie ma ograniczenia prędkości",
        ),
        (
            "It is no fault if the signals or the timetable slow the trains down. Otherwise give the track a limit (velocity) below the speed which is told.",
            "To nie błąd, jeśli pociągi zwalniają według sygnałów lub rozkładu. W innym razie podaj ograniczenie (velocity) poniżej wymienionej prędkości.",
        ),
    ),
    (
        Kind::LoadNotTaken,
        (
            "The vehicle doesn't take the load \"{target}\"",
            "Pojazd nie przyjmuje ładunku „{target}”",
        ),
        (
            "Take one of the loads in LoadAccepted of its .fiz file, or leave the load out; the vehicle is empty now.",
            "Wybierz ładunek z LoadAccepted w pliku .fiz pojazdu albo go usuń; teraz pojazd jest pusty.",
        ),
    ),
    (
        Kind::HalfVehicle,
        (
            "Nothing uses the file: {target}",
            "Nic nie używa tego pliku: {target}",
        ),
        (
            "It is no vehicle without its pair, and no other file includes it. It may be left over.",
            "Bez pary nie jest pojazdem i żaden plik go nie dołącza. Może to być pozostałość.",
        ),
    ),
];
