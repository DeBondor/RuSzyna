// SPDX-License-Identifier: MPL-2.0
//! The texts of the pictures of vehicles for the launcher.

/// Key, English, Polish.
pub(super) const TEXTS: &[(&str, &str, &str)] = &[
    (
        "portrait.no_vehicle",
        "There is no vehicle {vehicle} in the files.",
        "Nie ma w plikach pojazdu {vehicle}.",
    ),
    (
        "portrait.no_model",
        "The model of the vehicle {vehicle} can't be read: {reason}",
        "Nie da się odczytać modelu pojazdu {vehicle}: {reason}",
    ),
    (
        "portrait.nothing_seen",
        "Nothing is seen of the vehicle {vehicle}: its model is empty.",
        "Pojazdu {vehicle} nie widać: jego model jest pusty.",
    ),
    (
        "portrait.too_long",
        "A vehicle {length} m long doesn't fit in a picture of this scale.",
        "Pojazd o długości {length} m nie mieści się na obrazku w tej skali.",
    ),
    (
        "portrait.no_card",
        "The graphics card can't draw the picture: {reason}",
        "Karta graficzna nie może narysować obrazka: {reason}",
    ),
    (
        "portrait.no_folder",
        "There is no folder to keep the pictures of vehicles in.",
        "Nie ma folderu na obrazki pojazdów.",
    ),
    (
        "portrait.bad_line",
        "This isn't a wish for a picture: {reason}",
        "To nie jest prośba o obrazek: {reason}",
    ),
    (
        "portrait.long_line",
        "The line is too long.",
        "Wiersz jest za długi.",
    ),
    (
        "portrait.no_line",
        "The launcher can't be talked to: {reason}",
        "Nie da się porozumieć z programem startowym: {reason}",
    ),
];
