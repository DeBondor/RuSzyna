# RuSzyna: pełny plan

Stan na 22.12.2026, wersja 2. Analiza graczy i konkurencji jest w [ANALIZA-GRACZY.md](ANALIZA-GRACZY.md).
**[szacunek]** oznacza ocenę, a nie pomiar.

## 1. W skrócie

RuSzyna to darmowy, otwarty symulator kolei napisany w Rust. Wczytuje zawartość z zainstalowanej MaSzyny i dodaje to, czego w niej nie ma.

| Filar | Co dostaje gracz |
|---|---|
| **Launcher** | wybór jazdy, znajomi, dodatki i nauka w jednym oknie |
| **Dodatki z zip** | przeciągasz plik, instaluje się, a jednym kliknięciem cofasz |
| **Prawdziwy gracz** | postać, WASD, chodzenie po stacji i w jadącym składzie |
| **Multiplayer załogowy** | kod lub link, własne pociągi, wspólna obsługa jednego składu |
| **Łatwe budowanie** | `git clone`, `cargo run` i gotowe |

**Kolejność, która daje efekty najwcześniej:**

1. **Launcher najpierw, i to dla obecnej MaSzyny.** Jest użyteczny, zanim powstanie silnik, i od razu buduje społeczność.
2. **Potem wspólny spacer po scenerii.** To najprostszy prawdziwy multiplayer i test chodzenia bez czekania na fizykę.
3. **Dopiero potem jazda, wspólna jazda, ruch AI i role.**

## 2. Tożsamość i zasady

- **Własna gra, nie kopia.** Własna nazwa, logo, ikony, wygląd launchera, postacie, dźwięki interfejsu i teksty. openOMSI jest wzorem pod względem funkcji, nie wyglądu ani kodu.
- **Silnik** to port kodu MaSzyny na licencji MPL-2.0. RuSzyna też będzie na MPL-2.0.
- **Zasobów nie dołączamy.** Gra czyta je z instalacji MaSzyny gracza.
- **Folder MaSzyny jest dla silnika tylko do odczytu.** Jedyny wyjątek opisuje punkt 4.4.
- **Edytora nie przepisujemy.** To 192 tys. linii, czyli prawie jedna czwarta kodu. Scenerie dalej powstają w MaSzynie.

## 3. Launcher

Dziś StarterNG (C#, Avalonia) dobrze składa składy i uruchamia scenariusze. Nie znalazłem w nim instalowania dodatków, multiplayera, nauki ani dziennika jazd.

### 3.1 Ekrany

| Ekran | Zawartość |
|---|---|
| **Start** | „Kontynuuj", „Pierwsza jazda", zaproszenia od znajomych, nowości |
| **Jedź** | sceneria, scenariusz, pociąg, godzina, pogoda; duży przycisk „Jedź" |
| **Razem** | „Zaproś znajomych", „Dołącz kodem", serwery, wybór roli |
| **Skład** | budowanie składu z podglądem 3D, malowania, masa i długość, ostrzeżenia o sprzęgach |
| **Dodatki** | lista, instalacja, wyłączanie, konflikty, aktualizacje, autor i licencja |
| **Nauka** | lekcje dla konkretnych pojazdów, postęp |
| **Dziennik** | przejechane kilometry, punktualność, ocena jazdy, uprawnienia |
| **Ustawienia** | proste presety na wierzchu, reszta pod „Zaawansowane", wyszukiwarka |
| **Pomoc** | wykryte problemy z przyciskiem „Napraw", raport błędu bez danych osobowych |

### 3.2 Pierwsze uruchomienie

1. Launcher sam znajduje MaSzynę (Steam, Epic, GOG, ręczny folder).
2. Pyta o język i doświadczenie: „pierwszy raz", „trochę grałem", „znam się".
3. Robi krótki test sprzętu i sam ustawia grafikę.
4. Proponuje „Pierwszą jazdę". Cel: nowy gracz rusza pociągiem w mniej niż 5 minut.

### 3.3 Technika

- **Logika osobno od okna:** `rsz-launcher-core` i to samo w wierszu poleceń (`ruszyna addon install plik.zip`). Dzięki temu da się to testować.
- **Okno w Tauri 2.** Ładny interfejs powstaje szybko, a wiele osób zna HTML i CSS. Koszt: WebView2 na Windows i WebKitGTK na Linuksie. openOMSI wybrało to samo i musi utrzymywać łatki.
- **Podgląd 3D** robi silnik gry i oddaje obraz do okna.
- **Linki `ruszyna://`** do dołączania do sesji i otwierania strony dodatku. Link nigdy nie instaluje niczego bez pytania.
- **Aktualizacje** podpisane, kanały Stabilny i Testowy, powrót do poprzedniej wersji.
- **Języki:** polski i angielski kompletne od wersji 0.1. Brak tłumaczenia blokuje wydanie.

## 4. Dodatki

### 4.1 Jak to wygląda dla gracza

Przeciąga `.zip`, `.7z` lub `.rar` na okno. Widzi nazwę, autora, zawartość, rozmiar i ostrzeżenia. Klika „Zainstaluj". Może dodatek wyłączyć lub usunąć bez śladu.

### 4.2 Co się dzieje w środku

1. **Kontrola archiwum:** ścieżki wychodzące poza folder, bomby zip, limity rozmiaru, miejsce na dysku.
2. **Rozpoznanie:** `dynamic`, `scenery`, `models`, `textures`, `sounds`, `scripts` na dowolnej głębokości. Gdy folderów brak, po plikach `.fiz`, `.mmd`, `.scn`, `.e3d`.
3. **Sprawdzenie:** `rsz-check` czyta pliki i pokazuje błędy oraz brakujące zależności, zanim gracz ruszy w trasę.
4. **Instalacja do osobnego folderu** w całości albo wcale.
5. **Wpis w rejestrze:** wersja, suma kontrolna, lista plików. Na tym opiera się usuwanie, konflikty i porównywanie dodatków w multiplayerze.

### 4.3 Warstwy zamiast nadpisywania

Silnik widzi jeden folder złożony z warstw: dodatki gracza, a pod nimi MaSzyna. Wyłączenie dodatku to wyłączenie warstwy.

**Pułapka MaSzyny:** w Twojej instalacji jest 230 plików `textures.txt`, a kilka dodatków do jednej serii potrafi nadpisać sobie ten sam plik. RuSzyna ma łączyć ich wpisy, a nie wybierać jeden.

### 4.4 Tryb dla obecnej MaSzyny (wersja 0.1)

Obecny silnik nie zna warstw, więc launcher musi kopiować pliki do folderu gry. Robi to z dziennikiem i kopią każdego nadpisanego pliku, dzięki czemu „Cofnij" przywraca stan sprzed instalacji. Przed pierwszą instalacją pyta o zgodę.

### 4.5 Bezpieczeństwo i autorzy

- **Skrypty Pythona w dodatkach to zwykły kod z pełnym dostępem do komputera.** W RuSzynie działają w osobnym procesie z ograniczonymi prawami, a launcher pokazuje, że dodatek zawiera skrypty.
- **Katalog dodatków** wyłącznie za zgodą autorów. Bez zgody tylko link do strony autora.
- **Plik `ruszyna.toml` w dodatku jest opcjonalny**: nazwa, wersja, autor, licencja, zależności. Stare dodatki działają bez niego.

## 5. Prawdziwy gracz: postać i chodzenie

### 5.1 Sterowanie

| Klawisz | Działanie |
|---|---|
| `W` `A` `S` `D` | chodzenie |
| `Shift` | bieg |
| `Spacja`, `C` | podskok, kucnięcie |
| `E` | wstań, usiądź, otwórz, sprzęgnij, użyj |
| `F` | latarka |
| `V` | radio lub głos |

Litery w kabinie sterują pojazdem, dlatego są dwa zestawy: **siedzisz, to prowadzisz; stoisz, to chodzisz**. Wolna kamera zostaje do zdjęć i oglądania, a na serwerze można ją wyłączyć.

### 5.2 Jak chodzić w jadącym pociągu

- **Pozycja względem pojazdu, nie świata.** Gracz w wagonie ma zapisane „wagon 3, 2,1 m od środka". Przy 160 km/h nie drży i nie wypada przez ścianę.
- **Zmiana układu odniesienia** na stopniu, w drzwiach i na przejściu między wagonami. Zeskok przejmuje prędkość pociągu.
- **Przejście między wagonami** to ruchoma kładka liczona z położenia obu pojazdów, więc działa też na łuku.
- **Własny prosty kontroler:** kapsuła, stopnie do 45 cm, pochyłości, perony, drabinki. Pełna fizyka ciała nie jest potrzebna.
- **Potrącenie** kończy się czarnym ekranem i powrotem na peron. Bez krwi.

### 5.3 Skąd wziąć podłogę w wagonach

To największe ryzyko tego pomysłu, więc sprawdziłem Twoją instalację (1476 plików `.mmd`):

| Grupa | Ile | Wniosek |
|---|---:|---|
| Pojazdy z osobnym wnętrzem | 500 | dobry start |
| W tym pasażerskie | 243 | głównie Impuls, ELF, EN57 po modernizacji i część wagonów |
| Pojazdy z przedziałem maszynowym lub środkiem (`cab0`) | 514 | można przejść między kabinami |
| Bez wnętrza i kabiny | 932 | głównie wagony towarowe i inne; stopnie i pomosty wystarczą |

Modele nie mają powierzchni do chodzenia. Rozwiązanie:

1. **Automat** liczy z modelu wnętrza, gdzie jest podłoga, ściany i przejścia, i zapisuje wynik w pamięci podręcznej.
2. **Poprawka ręczna** w małym pliku `*.walk.toml` obok automatu, bez zmieniania modelu autora.
3. **Lista „przetestowane do chodzenia"** w launcherze, żeby gracz nie trafił na pudło bez podłogi.

Pierwszy cel to jedna lokomotywa, jeden Impuls i jeden wagon z rodziny 11xA. Liczby mówią, że wnętrze istnieje, ale nie mówią, czy jest kompletne. To sprawdza pierwszy prototyp.

### 5.4 Po co wychodzić z kabiny

| Czynność | Jak działa |
|---|---|
| Sprzęganie | wejdź między wagony, zahacz, połącz przewody, otwórz kurki |
| Próba hamulca | idź wzdłuż składu, sprawdź klocki, zgłoś przez radio |
| Obsługa składu | hamulce postojowe, sygnały końca pociągu, drzwi, usterki |
| Teren | zwrotnice ręczne, wykolejnice, telefon przy semaforze |
| Pasażerowie | odprawa, bilety, informacja |

Każdą z tych czynności da się też wykonać skrótem, żeby jazda w pojedynkę nie stała się uciążliwa.

### 5.5 Postacie

Własne modele RuSzyny: maszynista, kierownik pociągu, manewrowy, dyżurny, pasażer. Różne sylwetki, płcie i odcienie skóry. Ubiór ogólny, bez znaków prawdziwych przewoźników, dopóki nie ma ich zgody.

## 6. Multiplayer

### 6.1 Punkt wyjścia

W `D:\maszyna-mp` masz już multiplayer dla MaSzyny w C++: kod sesji, własny pociąg każdego gracza, powrót po zerwaniu i radiotelefon. Według Twoich notatek przeszło 16 z 16 automatycznych scenariuszy, a przed nim jest pierwszy test przez dwa prawdziwe łącza.

**RuSzyna przejmuje te decyzje**, a wyniki tego testu powinny trafić do jej projektu, zanim powstanie kod sieciowy.

### 6.2 Tryby

| Tryb | Dla kogo | Graczy |
|---|---|---:|
| **Znajomi** | jeden gracz zakłada, reszta wpisuje kod lub klika link | 2-8 |
| **Serwer** | działa cały czas, także na Linuksie bez ekranu | cel: 32 |
| **Spacer** | tylko chodzenie i zwiedzanie, wersja 0.2 | 2-8 |

### 6.3 Role

| Rola | Co robi | Wersja |
|---|---|---|
| Pasażer | wsiada, chodzi, jedzie | 0.4 |
| Maszynista | prowadzi swój pociąg | 0.4 |
| Manewrowy | sprzęga, ustawia zwrotnice, prowadzi przez radio | 0.6 |
| Kierownik pociągu | drzwi, odjazd, bilety | 0.6 |
| Dyżurny ruchu | semafory i przebiegi na swojej stacji | 0.7 |

Nieobsadzone role przejmuje AI. Gra we dwoje ma działać tak samo dobrze jak w osiem osób.

### 6.4 Kto o czym decyduje

| Rzecz | Decyduje |
|---|---|
| Moja postać | mój komputer, host sprawdza prędkość i miejsce |
| Pociąg, który prowadzę | mój komputer, więc nastawnik reaguje od razu |
| Semafory, zdarzenia, AI, pogoda, czas | host lub serwer |
| Sprzęgi, drzwi, hamulec w cudzym pociągu | ja proszę, komputer prowadzący pociąg wykonuje |
| Pociąg bez maszynisty | host |

### 6.5 Sieć

- **Biblioteka `iroh`** (Rust, wersja 1.x): połączenie bezpośrednie przez QUIC, szyfrowanie, a gdy się nie uda, przekaźnik. Zastępuje ręcznie pisane przebijanie się przez routery. Przed decyzją: prototyp na dwóch łączach i sprawdzenie limitów publicznych przekaźników.
- **Dwa kanały:** szybki dla ruchu, niezawodny dla czatu, drzwi, sprzęgów i dołączania.
- **Inni gracze pokazywani z małym opóźnieniem i wygładzaniem**, żeby się nie teleportowali.
- **Transfer postaci:** ok. 16 bajtów na stan, 20 razy na sekundę. Dla 31 innych graczy to ok. 10 KB/s plus nagłówki **[szacunek]**.
- **Dołączanie w trakcie:** pełny stan świata raz, potem tylko zmiany.
- **Zgodność dodatków:** launcher porównuje rejestry i mówi, czego brakuje. Plików z cudzym kodem nigdy nie wysyła automatycznie.

### 6.6 Porządek na serwerze

- Sesje znajomych są prywatne, a publiczna lista wymaga włączenia przez właściciela.
- Cudzego pociągu nie da się przejąć ani rozczepić bez zgody jego prowadzącego lub odpowiedniej roli.
- Wyciszanie, wyrzucanie, blokady, dziennik zdarzeń, wykrywanie zablokowanego toru.
- Zderzenia z cudzymi pociągami domyślnie wyłączone na serwerach publicznych.
- Głos działa tylko po naciśnięciu klawisza i nie jest nagrywany.

## 7. Silnik

Zasada: symulacja nie wie, że istnieje grafika ani sieć.

| Crate | Rola |
|---|---|
| `rsz-vfs` | warstwy: dodatki i MaSzyna |
| `rsz-formats` | `.scn/.inc/.scm`, `.fiz`, `.mmd`, `.e3d/.t3d`, `.mat`, rozkłady |
| `rsz-check` | sprawdzanie dodatków, używane też przez launcher |
| `rsz-physics` | napęd, hamulce, sprzęgi; `f64`, stały krok |
| `rsz-world` | tory, zwrotnice, sieć trakcyjna, zdarzenia, streaming |
| `rsz-walk` | postać, podłogi, drzwi, przejścia |
| `rsz-sim` | składy, AI, sygnalizacja, rozkład, role |
| `rsz-net` | sesje, synchronizacja, głos |
| `rsz-script` | Python w osobnym procesie, Lua, WASM |
| `rsz-render` | `wgpu`, pozycje względem kamery |
| `rsz-audio`, `rsz-input` | dźwięk; klawiatura, pady, pulpity UART |
| `rsz-app`, `rsz-server` | gra; serwer bez ekranu |
| `rsz-launcher-core`, `launcher` | logika launchera; okno Tauri |

- **`wgpu` bez Bevy.** Bevy zapowiada zmiany łamiące API mniej więcej co kwartał, a własny streaming i tak jest potrzebny.
- **Bez stanu globalnego.** W MaSzynie `Global.` występuje ok. 4500 razy i to on najbardziej utrudnia serwer i wątki.
- **Zakres portu:** po odjęciu edytora, testów i renderera OpenGL zostaje ok. 470 tys. linii C++. Port idzie według potrzeb kolejnych wersji, nie plik po pliku.

## 8. Łatwe budowanie

**Cel: od `git clone` do działającego okna w 10 minut na zwykłym komputerze, bez CMake i vcpkg.**

```sh
git clone https://github.com/<organizacja>/ruszyna
cd ruszyna
cargo run
```

- `rust-toolchain.toml` sam dobiera wersję Rusta.
- `cargo xtask doctor` mówi, czego brakuje w systemie i jak to zainstalować.
- `cargo xtask launcher`, `test`, `dist` to jedyne inne polecenia, które trzeba znać.
- **Mała własna sceneria testowa w repozytorium**, więc do programowania nie trzeba 125 GB danych.
- Launcher i Python są osobno. Kto pracuje nad fizyką, nie instaluje WebKitGTK.
- Każdy pull request dostaje gotową paczkę dla Windows i Linux do pobrania i sprawdzenia.
- CI buduje projekt od zera na czystym systemie raz dziennie. Gdy przestaje się budować, to błąd najwyższej wagi.

## 9. Wydania

Czas **[szacunek]** dla 3-5 osób po godzinach z pomocą AI. Jedyny punkt odniesienia to openOMSI, więc niepewność jest duża.

| Wersja | Co dostaje gracz | Warunek wydania | Czas |
|---|---|---|---|
| **0.1 Launcher** | nowy launcher dla obecnej MaSzyny, dodatki z zip, naprawa problemów | 50 prawdziwych dodatków instaluje się i cofa bez śladu | 1-3 mies. |
| **0.2 Spacer** | własny silnik pokazuje scenerię, WASD, znajomi na jednej stacji | 4 osoby chodzą przez godzinę przez internet; FPS nie gorszy niż MaSzyna z Vulkanem | 3-5 mies. |
| **0.3 Pierwsza jazda** | jedna lokomotywa i jeden EZT, kabina, asystent, wyjście z kabiny, sprzęganie | fizyka zgodna z C++ w tolerancji; 8 z 10 nowych osób rusza w 5 minut | 4-8 mies. |
| **0.4 Razem** | własne pociągi, chodzenie w jadącym składzie, pasażer, radio | 8 osób przez 2 godziny bez zerwania; nikt nie wypada z wagonu | 3-5 mies. |
| **0.5 Ruch** | pociągi AI, sygnalizacja, rozkłady, ekrany w kabinach | 20 popularnych scenariuszy przechodzi w całości | 6-10 mies. |
| **0.6-0.9 Załoga** | role, dyżurny, dziennik służby, żywe stacje, serwer publiczny | tydzień pracy serwera bez restartu | 4-6 mies. |
| **1.0** | to samo, stabilnie | brak znanych błędów blokujących | |

Pierwsza jazda wychodzi po ok. 8-16 miesiącach, a 1.0 po ok. 2-3 latach.

**Równolegle od początku:** fizyka bez okna, porównywana z C++. To najdłuższa praca i nie może czekać na 0.3.

**Zmieniamy kurs, gdy:** 0.1 nie zdobędzie użytkowników, prototyp chodzenia pokaże, że wnętrza się nie nadają, fizyka nie zgadza się z C++ albo przez kwartał pracuje jedna osoba.

## 10. Pierwsze 30 dni

| # | Zadanie | Gotowe, gdy |
|---|---|---|
| 1 | Repozytorium, MPL-2.0, CI, zasady współpracy | czysty komputer buduje projekt |
| 2 | Wiadomość do zespołu MaSzyny i MaSzyna: Reloaded | wysłana, odpowiedź zapisana |
| 3 | Zestaw 50 prawdziwych dodatków do testów | lista z autorami i źródłem |
| 4 | Rozpoznawanie i bezpieczne rozpakowanie archiwów | testy na złośliwych plikach przechodzą |
| 5 | Instalacja z dziennikiem i „Cofnij" | folder po cofnięciu identyczny co do bajtu |
| 6 | Łączenie `textures.txt` | trzy dodatki do jednej serii działają razem |
| 7 | Projekt własnego wyglądu launchera | makiety Start, Jedź, Dodatki |
| 8 | Okno: Start, Jedź, Dodatki, Pomoc | uruchamia obecną MaSzynę |
| 9 | Parser `.fiz` i `.mmd` | wszystkie pliki z instalacji wczytane lub z jasnym błędem |
| 10 | **Prototyp podłogi:** automat na trzech pojazdach | wiadomo, czy chodzenie po składzie jest wykonalne |
| 11 | **Prototyp `iroh`** na dwóch różnych łączach | wiadomo, czy łączenie kodem działa |
| 12 | Test `D:\maszyna-mp` przez dwa łącza | wnioski dopisane do punktu 6 |

Zadania 10 i 11 sprawdzają dwa największe pomysły, zanim pochłoną miesiące pracy.

## 11. Jakość

- **Fizyka:** ten sam scenariusz w C++ i w Rust, porównanie prędkości, prądów, ciśnień i sił krok po kroku. MaSzyna ma do tego 3299 testów i prawdziwe pojazdy.
- **Chodzenie:** automat przechodzi każdy przetestowany pojazd od końca do końca, także przy 160 km/h i na łuku.
- **Sieć:** symulator opóźnień i utraty pakietów, a przed wydaniem prawdziwe łącza.
- **Pliki z internetu:** fuzzing parserów, archiwów i protokołu.
- **Kod z AI:** dozwolony, ale z przeglądem człowieka i testem. Bez kopiowania kodu openOMSI z licencją AGPL.

## 12. Ryzyka

| Ryzyko | Co robimy |
|---|---|
| Wnętrza nie nadają się do chodzenia | prototyp w pierwszym miesiącu, lista sprawdzonych pojazdów |
| Zakres nas przerośnie | każda wersja jest użyteczna sama, role i serwer dopiero po 0.5 |
| Fizyka „prawie dobra" odrzuci graczy | porównanie z C++ od początku |
| MaSzyna doda to samo wcześniej | launcher i mechanizm dodatków proponujemy też im, wspólne formaty |
| Podział społeczności | rozmowa z zespołem i Reloaded przed ogłoszeniem |
| Złośliwe dodatki | izolowane skrypty, kontrola archiwów, jawne ostrzeżenia |
| Uciążliwi gracze | prywatnie domyślnie, uprawnienia do pociągów |
| Spór o zasoby | nic nie dołączamy; potwierdzenie od zespołu przed publiczną wersją 0.2 |

## 13. Licencje

To nie jest porada prawna.

- **Kod:** pliki przetłumaczone z C++ zostają na MPL-2.0 z notami o autorach.
- **Zasoby:** licencja MaSzyny wymaga zgody autora na użycie części symulatora do celów niezwiązanych z użyciem w Symulatorze. Nie jest jasne, czy obejmuje to nowy silnik. Wersji 0.1 to nie dotyczy, bo uruchamia oryginalną grę.
- **openOMSI:** kod od 14.10.2026 jest na AGPL, więc go nie kopiujemy. Starszy, do commita `8e9a6139a`, jest na MIT.

## 14. Do decyzji

| Decyzja | Moja propozycja |
|---|---|
| Nazwa | RuSzyna |
| Pierwsze pojazdy | EU07 jako lokomotywa, Impuls jako EZT z wnętrzem |
| Pierwsza sceneria | mała, np. Całkowo, do potwierdzenia po testach |
| Okno launchera | Tauri 2 |
| Skąd ludzie | ogłoszenie razem z działającą wersją 0.1, nie wcześniej |

## Źródła

- https://github.com/MaSzyna-EU07/maszyna (`staging` 60bdf66ce), https://github.com/MaSzyna-EU07/StarterNG (fb51b4a)
- https://github.com/openOMSI-org/openOMSI (f3d190741), https://github.com/MaSzyna-Reloaded
- https://iroh.computer/blog/v1, https://docs.rs/crate/bevy/0.18.1/source/README.md
- Lokalnie: `D:\maszyna-mp\docs`, instalacja MaSzyny na `D:\SteamLibrary` (tylko odczyt)
