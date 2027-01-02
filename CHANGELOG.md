# Changes

What players notice, the newest version first. The release page takes its text from here (`cargo xtask version --notes`), so each version has a part in
English and one in Polish. How versions are numbered: [xtask](xtask/README.md).

## 0.2.1

### English

- **Windows: the launcher starts.** That in the packages of 0.1.0 and 0.2.0 ended with "entry point not found" before it showed anything. They can't update themselves, so download this version by hand once.
- All the rest is as in 0.2.0: [what is new in it](https://github.com/DeBondor/RuSzyna/blob/main/CHANGELOG.md#020). Who plays 0.2.0 can go on with the saved drives.

### Polski

- **Windows: launcher się uruchamia.** Ten z paczek 0.1.0 i 0.2.0 kończył się błędem „nie znaleziono punktu wejścia”, zanim cokolwiek pokazał. Nie umieją się same zaktualizować, więc tę wersję trzeba raz pobrać ręcznie.
- Cała reszta jest taka jak w 0.2.0: [co w niej nowego](https://github.com/DeBondor/RuSzyna/blob/main/CHANGELOG.md#020). Jazdy zapisane w 0.2.0 działają dalej.

## 0.2.0

### English

#### Before you update

- Drives saved by 0.1.0 can't be opened.
- All who play together need 0.2.0 and the same add-ons. A server lets in only players with the same files, unless comparing them is switched off.
- 0.1.0 can't update itself, so download this version by hand. From now on the launcher does it.
- Each scenery takes longer to start once, as its cache is made anew.

#### Added

- **Updates:** the launcher looks for new versions on GitHub, fetches them and puts them in the next time it is opened (Windows and Linux). It can be switched off, and you can go back to the version before.
- **Overhead line:** brackets and tensioning devices made of real parts, and shadows of the wires. Dust and snow on them can be switched on.
- **Along the line:** power lines, bridges, platforms, walls, obstacles, and disconnectors to click.
- **Picture:** shaped headlights, a moon with a face, dark fog in tunnels, eyes that get used to the light of the cab, insects on the windscreen, blades of grass, snow behind trains, fireworks on New Year's Eve.
- **Sound:** rail joints and switches by their gaps, brakes, doors and other details of vehicles.
- **Signals and routes:** sceneries can write signals by their meaning, and routes can be set on the map. An instructor also works lamps, end signals and couplers there.
- **Trains:** several supply systems, more exact electrodynamic brakes, generator sets, bank engines, newer rules for shunting, and ETCS balises beside the track.
- **Steam locomotives:** they drive, smoke and sound. No vehicle of MaSzyna has the figures for one yet.
- **Roads:** buses stop in their bays.
- **Lessons** that teach driving step by step, and a **debug window** with twelve pages.
- **Sceneries:** the whole Lua interface, their own weather and climate, levels of water. A saved drive survives a small change of its scenery.
- **Playing together:** who comes in again keeps the role, the torches of others can be seen, and trains are handed over between people and the computer.
- **Settings:** those of the original, in the launcher and in the game.

#### Added, but off until you switch it on

- Hills to the horizon, a round planet, generated trees, the real weather at the train.
- Reflections by ray tracing, a picture between every two drawn ones, a quicker answer to the controls.
- Screens, panels and side views on other monitors, and the timetable and cab screens on a phone (never tried on a real phone).
- VR headsets through OpenXR (never tried with a real one).
- Less detail far away, and less memory on very long lines.

#### Repaired

- **Tomaszewo:** engines far from the supply lost their voltage and opened their main switches every few seconds. Power sources without a place now feed the whole of their section.
- **Tomaszewo:** nearly the whole section 2d had no voltage.
- A substation opened its breaker when braking trains gave back more current than the others took.
- Dark screens in a cab without a word of why: the launcher and the game now say that an add-on was installed without its scripts.
- Stalls when playing together on large sceneries, and uneven trains of others on a bad line.
- Bars of drops on the seal around side windows.
- On a Mac the game starts and draws (tried on one Mac mini M4).

#### Known faults

- A train longer than the siding it begins on derails at once. The launcher warns of it.
- Two EU04 in multiple can pass a signal at danger from 52 and 64 km/h.

### Polski

#### Zanim zaktualizujesz

- Jazd zapisanych w 0.1.0 nie da się otworzyć.
- Do wspólnej gry wszyscy potrzebują wersji 0.2.0 i tych samych dodatków. Serwer wpuszcza tylko graczy z takimi samymi plikami, chyba że wyłączy się ich porównywanie.
- Wersja 0.1.0 nie umie się zaktualizować, więc tę trzeba pobrać ręcznie. Od teraz robi to launcher.
- Każda sceneria raz uruchomi się dłużej, bo gra buduje od nowa jej pamięć podręczną.

#### Dodane

- **Aktualizacje:** launcher szuka nowych wersji na GitHubie, pobiera je i instaluje przy następnym otwarciu (Windows i Linux). Można to wyłączyć, można też wrócić do poprzedniej wersji.
- **Sieć trakcyjna:** wysięgniki i urządzenia naprężające z prawdziwych części oraz cienie przewodów. Kurz i śnieg na nich można włączyć.
- **Przy torze:** linie energetyczne, mosty, perony, mury, przeszkody i odłączniki, które można kliknąć.
- **Obraz:** kształtne światła reflektorów, księżyc z twarzą, ciemna mgła w tunelach, wzrok przyzwyczajający się do światła w kabinie, owady na szybie, źdźbła trawy, śnieg za pociągami, fajerwerki w sylwestra.
- **Dźwięk:** złącza szyn i rozjazdy według ich szczelin, hamulce, drzwi i inne szczegóły pojazdów.
- **Sygnały i przebiegi:** scenerie mogą opisywać sygnały ich znaczeniem, a przebiegi ustawia się na mapie. Instruktor obsługuje tam także lampy, sygnały końca pociągu i sprzęgi.
- **Pociągi:** kilka systemów zasilania, dokładniejsze hamulce elektrodynamiczne, agregaty, lokomotywy popychające, nowsze zasady manewrów i balisy ETCS przy torze.
- **Parowozy:** jeżdżą, dymią i słychać je. Żaden pojazd MaSzyny nie ma jeszcze potrzebnych danych.
- **Drogi:** autobusy zatrzymują się w zatokach.
- **Lekcje**, które uczą jazdy krok po kroku, i **okno diagnostyczne** z dwunastoma stronami.
- **Scenerie:** pełny interfejs Lua, własna pogoda i klimat, poziomy wody. Zapisana jazda przetrwa drobną zmianę scenerii.
- **Wspólna gra:** kto wróci do sesji, zachowuje rolę, widać latarki innych, a pociągi można przekazywać między ludźmi i komputerem.
- **Ustawienia:** te z oryginału, w launcherze i w grze.

#### Dodane, ale wyłączone, dopóki ich nie włączysz

- Wzgórza aż po horyzont, okrągła planeta, generowane drzewa, prawdziwa pogoda w miejscu pociągu.
- Odbicia ze śledzeniem promieni, klatki pośrednie, szybsza reakcja na sterowanie.
- Ekrany, panele i widoki boczne na innych monitorach oraz rozkład jazdy i ekrany kabiny na telefonie (niesprawdzone na prawdziwym telefonie).
- Gogle VR przez OpenXR (niesprawdzone na prawdziwych goglach).
- Mniej szczegółów w oddali i mniejsze zużycie pamięci na bardzo długich liniach.

#### Naprawione

- **Tomaszewo:** lokomotywy daleko od zasilania co kilka sekund traciły napięcie i otwierał się ich wyłącznik szybki. Źródła bez podanego miejsca zasilają teraz cały swój odcinek.
- **Tomaszewo:** prawie cała sekcja 2d nie miała napięcia.
- Podstacja wyłączała się, gdy hamujące pociągi oddawały do sieci więcej prądu, niż pobierały inne.
- Ciemne ekrany w kabinie bez słowa wyjaśnienia: launcher i gra mówią teraz, że dodatek zainstalowano bez skryptów.
- Przycięcia podczas wspólnej gry na dużych sceneriach i nierówna jazda cudzych pociągów na słabym łączu.
- Paski kropel na uszczelce wokół bocznych szyb.
- Na Macu gra uruchamia się i rysuje obraz (sprawdzone na jednym Macu mini M4).

#### Znane błędy

- Pociąg dłuższy niż tor, na którym zaczyna, od razu się wykoleja. Launcher przed tym ostrzega.
- Dwa EU04 w trakcji wielokrotnej potrafią przejechać sygnał „Stój” przy 52 i 64 km/h.
