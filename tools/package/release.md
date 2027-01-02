**Early development.** Things are missing and things will break. What works and what doesn't is in the [README](https://github.com/DeBondor/RuSzyna#status).

| System | File |
| --- | --- |
| Windows 10 and 11, 64-bit | `ruszyna-{version}-windows-x86_64.zip` |
| Linux, 64-bit, glibc 2.35 or newer | `ruszyna-{version}-linux-x86_64.zip` |
| macOS 12 or newer, Apple silicon | `ruszyna-{version}-macos-aarch64.dmg` |

**Only the Windows version has been played.** That for macOS was started on one Mac mini (M4) and drew what it should; nobody has driven a train in it yet. That for Linux was built and its command line started by a machine.

## What is new

{changes}

## How to start

- **Windows, Linux:** unpack the whole folder and open `ruszyna-launcher`. Windows may warn of an unknown publisher: *More info > Run anyway*.
- **macOS:** open the image and drag RuSzyna to Applications. The program isn't notarised by Apple, so the first start is refused: allow it in *System Settings > Privacy & Security > Open Anyway*.
- **From RuSzyna 0.2.0 on** the launcher fetches newer versions by itself (Windows and Linux): see *Updates* in its settings.

You need a graphics card with Vulkan or DirectX 12 (on macOS: Metal). **You also need an installed MaSzyna**, whose sceneries, vehicles and sounds RuSzyna uses; the package has none of its own.

## Po polsku

**Wczesna wersja rozwojowa.** Części rzeczy brakuje, a część będzie się psuć. **Grano tylko w wersję dla Windowsa.** Wersja dla macOS działa na jednym sprawdzonym Macu mini (M4) i rysuje obraz poprawnie, ale nikt jeszcze nie prowadził w niej pociągu. Wersję dla Linuksa zbudował automat i sprawdził tylko, czy uruchamia się jej wiersz poleceń.

### Co nowego

{zmiany}

### Jak uruchomić

- **Windows, Linux:** rozpakuj cały folder i otwórz `ruszyna-launcher`. Jeśli Windows ostrzega przed nieznanym wydawcą: *Więcej informacji > Uruchom mimo to*.
- **macOS (Apple silicon):** otwórz obraz i przeciągnij RuSzynę do Aplikacji. Pierwsze uruchomienie zostanie zablokowane: zezwól na nie w *Ustawienia systemowe > Prywatność i ochrona > Otwórz mimo to*.
- **Od wersji 0.2.0** launcher sam pobiera nowsze wersje (Windows i Linux): zobacz *Aktualizacje* w jego ustawieniach.

**Potrzebna jest też zainstalowana MaSzyna**, bo RuSzyna korzysta z jej scenerii, pojazdów i dźwięków, a paczka nie ma własnych.

RuSzyna is an unofficial project and not affiliated with the MaSzyna team.
