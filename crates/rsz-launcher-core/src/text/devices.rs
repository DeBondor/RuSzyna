// SPDX-License-Identifier: MPL-2.0
//! Of gamepads, desks and other devices.

pub(super) const TEXTS: super::Table = &[
    (
        "devices.no_pads",
        "Gamepads can't be used: {reason}",
        "Nie można używać padów: {reason}",
    ),
    (
        "devices.no_port",
        "The desk is set to {port}, and there is no such port now.",
        "Pulpit jest ustawiony na {port}, a takiego portu teraz nie ma.",
    ),
    (
        "devices.choose_port",
        "Choose the port of the desk first.",
        "Najpierw wybierz port pulpitu.",
    ),
    (
        "devices.no_baud",
        "A port has no rate of {baud}.",
        "Port nie ma prędkości {baud}.",
    ),
    (
        "devices.motion",
        "The motion platform can't be used: {reason}",
        "Nie można używać platformy ruchowej: {reason}",
    ),
    (
        "devices.no_control",
        "There is no button or axis {name}.",
        "Nie ma przycisku ani osi {name}.",
    ),
    (
        "devices.not_here",
        "\"{action}\" can't be done by a button here.",
        "„{action}” nie może tu być pod przyciskiem.",
    ),
    (
        "pad.south",
        "Lower button (A, ✕)",
        "Dolny przycisk (A, ✕)",
    ),
    (
        "pad.east",
        "Right button (B, ○)",
        "Prawy przycisk (B, ○)",
    ),
    (
        "pad.west",
        "Left button (X, □)",
        "Lewy przycisk (X, □)",
    ),
    (
        "pad.north",
        "Upper button (Y, △)",
        "Górny przycisk (Y, △)",
    ),
    (
        "pad.left_bumper",
        "Left shoulder (LB, L1)",
        "Lewy górny (LB, L1)",
    ),
    (
        "pad.right_bumper",
        "Right shoulder (RB, R1)",
        "Prawy górny (RB, R1)",
    ),
    (
        "pad.back",
        "Back (View, Share)",
        "Wstecz (View, Share)",
    ),
    (
        "pad.start",
        "Start (Menu, Options)",
        "Start (Menu, Options)",
    ),
    (
        "pad.left_thumb",
        "Pressing the left stick",
        "Wciśnięcie lewej gałki",
    ),
    (
        "pad.right_thumb",
        "Pressing the right stick",
        "Wciśnięcie prawej gałki",
    ),
    (
        "pad.dpad_up",
        "Cross up",
        "Krzyżak w górę",
    ),
    (
        "pad.dpad_right",
        "Cross right",
        "Krzyżak w prawo",
    ),
    (
        "pad.dpad_down",
        "Cross down",
        "Krzyżak w dół",
    ),
    (
        "pad.dpad_left",
        "Cross left",
        "Krzyżak w lewo",
    ),
    (
        "pad.guide",
        "Button with the maker's sign",
        "Przycisk ze znakiem producenta",
    ),
    (
        "pad.button",
        "Button {number}",
        "Przycisk {number}",
    ),
    (
        "pad.left_x",
        "Left stick sideways",
        "Lewa gałka w bok",
    ),
    (
        "pad.left_y",
        "Left stick up and down",
        "Lewa gałka w górę i w dół",
    ),
    (
        "pad.right_x",
        "Right stick sideways",
        "Prawa gałka w bok",
    ),
    (
        "pad.right_y",
        "Right stick up and down",
        "Prawa gałka w górę i w dół",
    ),
    (
        "pad.left_trigger",
        "Left trigger (LT, L2)",
        "Lewy spust (LT, L2)",
    ),
    (
        "pad.right_trigger",
        "Right trigger (RT, R2)",
        "Prawy spust (RT, R2)",
    ),
    (
        "pad.axis",
        "Axis {number}",
        "Oś {number}",
    ),
    (
        "pad.sideways",
        "sideways",
        "w bok",
    ),
    (
        "pad.along",
        "up and down",
        "w górę i w dół",
    ),
    (
        "pad.value",
        "{action} ({side})",
        "{action} ({side})",
    ),
    (
        "pad.pair",
        "{negative} / {positive}",
        "{negative} / {positive}",
    ),
    (
        "pad.no_use",
        "nothing",
        "nic",
    ),
];
