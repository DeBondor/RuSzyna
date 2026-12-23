// SPDX-License-Identifier: MPL-2.0
//! Of the computer and of what is wrong with it or with the game.

pub(super) const TEXTS: super::Table = &[
    (
        "hardware.little_memory",
        "The computer has {size} of memory. Large sceneries need 8 GiB or more; choose small ones and low settings.",
        "Komputer ma {size} pamięci. Duże scenerie potrzebują co najmniej 8 GiB; wybieraj małe i niskie ustawienia.",
    ),
    (
        "hardware.no_driver",
        "There is no driver of a graphics card, so the processor would have to draw everything. Install the driver of the maker of the card.",
        "Nie ma sterownika karty graficznej, więc wszystko rysowałby procesor. Zainstaluj sterownik producenta karty.",
    ),
    (
        "hardware.old_driver",
        "The driver of {card} is from {date}, about {years} years old. Look for a newer one: {page}",
        "Sterownik karty {card} jest z {date}, ma około {years} lat. Poszukaj nowszego: {page}",
    ),
    (
        "hardware.two_cards",
        "There are two graphics cards. The game should use {strong}; if it is slow, check in the settings of the system that it doesn't use {weak}.",
        "Są dwie karty graficzne. Gra powinna używać {strong}; jeśli działa wolno, sprawdź w ustawieniach systemu, czy nie używa {weak}.",
    ),
    (
        "hardware.weak_card",
        "{card} is a part of the processor and shares its memory. Low settings suit it best.",
        "{card} jest częścią procesora i dzieli z nim pamięć. Najlepsze będą dla niej niskie ustawienia.",
    ),
    (
        "hardware.small_card",
        "{card} has {size} of memory. Limit the size of textures if pictures stutter.",
        "{card} ma {size} pamięci. Jeśli obraz się zacina, ogranicz rozmiar tekstur.",
    ),
];
