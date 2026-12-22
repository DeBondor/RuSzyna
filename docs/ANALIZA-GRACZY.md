# Co przyciągnie graczy do RuSzyny

Stan na 22.12.2026. Oceny w skali 1-5 są moją oceną, a nie pomiarem. Plan prac jest w [PLAN.md](PLAN.md).

## 1. Najważniejsze wnioski

1. **Nowych graczy traci się w pierwszych 15 minutach.** To najczęstszy powód negatywnych recenzji MaSzyny: nie wiadomo, jak ruszyć, a część opisów sterowania jest tylko po polsku.
2. **Chodzenie i multiplayer razem to realna luka na rynku.** Nie znalazłem gry kolejowej, która oficjalnie łączy chodzenie po składzie, multiplayer, darmowość i mody.
3. **Samo chodzenie nie wystarczy.** Musi dawać coś do roboty: sprzęganie, próbę hamulca, odprawę, zwrotnice, sprawdzenie biletów.
4. **Chodzenie nie zastąpi samouczka.** Pierwsza rzecz przyciąga, druga zatrzymuje. Potrzebne są obie.

## 2. Skąd to wiadomo

| Źródło | Co pokazuje | Ograniczenie |
|---|---|---|
| 29 recenzji MaSzyny na Steam, w tym 10 negatywnych | co najmniej 6 z 10 negatywnych: nie wiadomo, jak grać; co najmniej 4 z 10: opisy tylko po polsku; 2 z 10: awarie; 1 z 10: grafika | mała próbka |
| Ok. 60 tematów z forum Steam | scenariusze się nie uruchamiają, awarie, starter wymaga dużych poprawek, rozmiar pobierania, „nie mogę chodzić po pociągu", skąd wziąć scenerie z forum | same tytuły |
| Gracze online na Steam 22.12.2026 wieczorem | OMSI 2: 1010, SimRail: 635, Derail Valley: 355, MaSzyna: 140 | jeden pomiar, bez innych sklepów |
| Kod MaSzyny `staging` i StarterNG | czego nie ma dziś | gałęzie robocze mogą mieć więcej |
| Prośby graczy w openOMSI | chodzenie po mapie, tryb pasażera online, wybór postaci, czat głosowy, żywsze AI | gracze autobusów, nie pociągów |

Co wynika z liczb: MaSzyna jest darmowa i ma bardzo dobre oceny, a gra w nią jednocześnie ok. 4,5 razy mniej osób niż w płatny SimRail. Problemem nie jest więc cena ani realizm, tylko próg wejścia i brak wspólnej gry.

## 3. Konkurencja

| | Chodzenie | Multiplayer | Mody | Cena | Czego brakuje graczom |
|---|---|---|---|---|---|
| **MaSzyna dziś** | nie, tylko ruch w kabinie i wolna kamera | wczesny, testowy | tak, ręcznie | darmowa | wejście dla nowych, wspólna gra |
| **SimRail** | częściowe, zakresu nie potwierdziłem | tak, z dyżurnym ruchu | nie znalazłem informacji | płatny | według recenzji: manewry w multiplayerze, lepsza komunikacja, nauka dyżurnego bez presji |
| **Train Sim World 6** | tak | sklepy podają tryb dla jednego gracza | ograniczone | płatny, dużo DLC | wspólna gra |
| **Derail Valley** | tak | tylko mody, twórcy pisali, że nie planują | tak, ponad 1200 na Nexusie | płatny | oficjalny multiplayer |
| **RuSzyna, cel** | **tak, w jadącym składzie** | **tak, jako załoga** | **tak, z zip** | **darmowa** | |

**Zdanie, które ma sprzedać grę:** „Darmowa polska kolej, w której razem ze znajomymi obsługujesz cały pociąg, a nie tylko siedzisz w kabinie".

## 4. Dla kogo

| Gracz | Czego chce | Co go zatrzyma | Co go odstraszy |
|---|---|---|---|
| **Nowy, ciekawy kolei** | ruszyć w 3 minuty | asystent, krótkie zadania | 200 klawiszy bez opisu |
| **Paczka znajomych** | śmiać się i coś robić razem | role, kod sesji, radio | instalowanie VPN-a, różne wersje dodatków |
| **Obecny gracz MaSzyny** | realizm i swoje dodatki | zgodność, brak uproszczeń na siłę | zepsuta fizyka |
| **Twórca dodatków** | żeby ludzie mieli jego pracę | łatwa instalacja, czytelne błędy, licencja i autor na wierzchu | przepakowywanie bez zgody |
| **Gracz zagraniczny** | polska kolej po angielsku | pełne tłumaczenie | napisy tylko po polsku |

## 5. Funkcje, których MaSzyna dziś nie ma

„Nie ma" oznacza, że nie znalazłem tego w `staging` ani w StarterNG. Kolejność według stosunku wpływu do kosztu.

| # | Funkcja | Dla kogo | Wpływ | Koszt | Kiedy |
|---|---|---|---:|---:|---|
| 1 | **Instalacja dodatków z zip** z cofaniem | wszyscy | 5 | 2 | 0.1 |
| 2 | **Podpowiedzi na elementach kabiny** w języku gracza | nowi | 5 | 2 | 0.3 |
| 3 | **Asystent uruchamiania**: podświetla następną czynność i mówi po co | nowi | 5 | 3 | 0.3 |
| 4 | **„Pierwsza jazda w 3 minuty"** jednym przyciskiem | nowi | 5 | 3 | 0.3 |
| 5 | **Naprawa problemów w launcherze**: czego brakuje i co kliknąć | wszyscy | 4 | 2 | 0.1 |
| 6 | **Chodzenie po mapie** | wszyscy | 5 | 3 | 0.2 |
| 7 | **Chodzenie w jadącym składzie** | znajomi | 5 | 4 | 0.4 |
| 8 | **Dołączanie kodem lub linkiem** | znajomi | 5 | 4 | 0.2 dla pieszych, 0.4 dla pociągów |
| 9 | **Sprzęganie i próba hamulca ręką** | znajomi, realiści | 4 | 3 | 0.3 |
| 10 | **Role załogi**: maszynista, kierownik, manewrowy, dyżurny | znajomi | 5 | 4 | 0.6 |
| 11 | **Radiotelefon z zasięgiem i szumem** | znajomi | 4 | 2 | 0.4 |
| 12 | **Jazda jako pasażer** pociągiem gracza lub AI | znajomi, nowi | 4 | 2 | 0.4 |
| 13 | **Dziennik służby**: kilometry, punktualność, ocena jazdy, uprawnienia na serie | wszyscy | 4 | 3 | 0.6 |
| 14 | **Wydarzenia awaryjne**: usterka, uszkodzona zwrotnica, awaryjne holowanie | realiści, znajomi | 4 | 3 | 0.7 |
| 15 | **Tryb zdjęć i krótkie powtórki** | wszyscy, promocja | 3 | 2 | 0.5 |
| 16 | **Żywe stacje**: ludzie na peronie wsiadają i wysiadają | wszyscy | 4 | 4 | 0.6 |
| 17 | **Android jako dodatkowy pulpit** lub rozkład | realiści | 3 | 3 | po 1.0 |
| 18 | **VR przez OpenXR**; MaSzyna ma tylko opcjonalne OpenVR | nisza | 2 | 4 | po 1.0 |

## 6. Pomysły, które wyróżnią RuSzynę

1. **Załoga jednego pociągu.** Jedna osoba prowadzi, druga sprawdza skład, zamyka drzwi i daje odjazd. To najmocniejszy pomysł na filmy i transmisje.
2. **Manewry we dwoje.** Manewrowy stoi na stopniu, podaje przez radio odległość, sprzęga i łączy przewody. Nawet mała stacja daje godzinę zabawy, więc nie trzeba ogromnej mapy.
3. **Próba hamulca na piechotę.** Ktoś idzie wzdłuż składu i patrzy, czy klocki dociskają. Fizyka hamulców MaSzyny jest do tego idealna, a dziś nikt jej nie widzi z bliska.
4. **Serwer „Stacja".** Mapa działa cały czas, kursują pociągi AI, a gracz wchodzi, bierze wolną służbę i oddaje ją następnemu.
5. **Dołącz jako pasażer.** Znajomy klika link i po wczytaniu siedzi w pociągu. Zero wiedzy na start, a po chwili sam chce prowadzić.
6. **Tygodniowa służba.** Co tydzień jeden wspólny scenariusz dla wszystkich i porównanie płynności jazdy.

## 7. Czego nie robić na początku

- **Ścigania się na grafikę.** Na forum gracze częściej piszą o uruchamianiu, awariach i sterowaniu.
- **Setek graczy na serwerze.** 8 osób, które działają bez przycięć, jest warte więcej niż 100 z opóźnieniem.
- **Własnego edytora.** Edytor MaSzyny jest rozbudowany i ma już samouczek.
- **Pieniędzy, skrzynek i waluty w grze.** Licencja zasobów wymaga zgody autorów na odpłatność, a społeczność by tego nie wybaczyła.
- **Uproszczonej fizyki dla wszystkich.** Uproszczenia mają być w asystencie, nie w symulacji.

## 8. Po czym poznamy, że działa

Statystyki tylko za zgodą gracza i bez danych osobowych.

| Miara | Cel w wersji 1.0 |
|---|---|
| Czas od uruchomienia launchera do ruszenia pociągu, nowy gracz | poniżej 5 minut u 8 z 10 testerów |
| Udane instalacje dodatków z zip bez pomocy | co najmniej 95% zestawu testowego |
| Dołączenie do znajomego | poniżej 60 sekund od wklejenia kodu, bez wczytywania mapy |
| Sesje multiplayer zakończone bez zerwania | co najmniej 98% |
| Gracze, którzy wrócili po tygodniu | mierzyć od 0.1 i poprawiać |

## Źródła

- Recenzje i forum: https://steamcommunity.com/app/1033030/reviews/ i https://steamcommunity.com/app/1033030/discussions/
- SimRail: https://store.steampowered.com/app/1422130 i https://gamepressure.com/games/simrail-2021/z25d3f
- Derail Valley: https://steamcommunity.com/app/588030/discussions/ i https://www.nexusmods.com/derailvalley/mods/
- Train Sim World 6: https://store.steampowered.com/app/3656800/
- openOMSI: https://github.com/openOMSI-org/openOMSI/issues
- StarterNG: https://github.com/MaSzyna-EU07/StarterNG
