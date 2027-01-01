// SPDX-License-Identifier: MPL-2.0
//! The texts about reflections by ray tracing.

/// By key, in English and in Polish.
pub(super) const TEXTS: &[(&str, &str, &str)] = &[
    (
        "rays.none",
        "Not available: the graphics card or its driver has no ray tracing on this graphics interface. Reflections come from the picture and the sky.",
        "Niedostępne: karta graficzna lub jej sterownik nie ma śledzenia promieni w tym interfejsie graficznym. Odbicia biorą się z obrazu i nieba.",
    ),
    (
        "rays.few",
        "Not available: the graphics card takes too few textures at a time. Reflections come from the picture and the sky.",
        "Niedostępne: karta graficzna przyjmuje za mało tekstur naraz. Odbicia biorą się z obrazu i nieba.",
    ),
    (
        "rays.refused",
        "Not available: the driver of the graphics card refused ray tracing. Reflections come from the picture and the sky.",
        "Niedostępne: sterownik karty graficznej odmówił śledzenia promieni. Odbicia biorą się z obrazu i nieba.",
    ),
];
