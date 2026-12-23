// SPDX-License-Identifier: MPL-2.0
//! Of playing with others.

pub(super) const TEXTS: super::Table = &[
    (
        "session.no_network",
        "The network can't be used: {reason}",
        "Nie można użyć sieci: {reason}",
    ),
    (
        "session.too_long",
        "The host hasn't answered in time. Ask whether the session is still open, and try again.",
        "Gospodarz nie odpowiedział na czas. Zapytaj, czy sesja jest nadal otwarta, i spróbuj ponownie.",
    ),
    (
        "session.same",
        "The session plays {scenery}, and everything it needs is here.",
        "Sesja gra na {scenery} i wszystko, czego potrzebuje, jest na tym komputerze.",
    ),
    (
        "session.different",
        "The session plays {scenery}, and this computer differs in {count} things. Install what is missing first.",
        "Sesja gra na {scenery}, a różnic na tym komputerze jest {count}. Najpierw zainstaluj to, czego brakuje.",
    ),
    (
        "servers.too_many",
        "The list of servers can have at most {most} entries.",
        "Lista serwerów może mieć najwyżej {most} pozycji.",
    ),
    (
        "servers.unknown",
        "This server isn't in the list.",
        "Tego serwera nie ma na liście.",
    ),
    (
        "servers.no_list",
        "The list of servers can't be read from {from}: {reason}",
        "Nie można odczytać listy serwerów z {from}: {reason}",
    ),
    (
        "servers.too_large",
        "What is at {from} is larger than {size}, so it is no list of servers.",
        "To, co jest pod {from}, ma więcej niż {size}, więc nie jest listą serwerów.",
    ),
    ("servers.added", "New servers: {count}.", "Nowe serwery: {count}."),
    (
        "servers.wrong_lines",
        "Lines without a code or a link of a session: {lines}.",
        "Wiersze bez kodu lub linku do sesji: {lines}.",
    ),
];
