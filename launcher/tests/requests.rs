// SPDX-License-Identifier: MPL-2.0
//! The window uses all the launcher can do.

use std::path::Path;

use rsz_launcher_core::launcher::Request;

/// The name of a request as it is written in the sources. A new request doesn't compile here until it is named, and then
/// the test below asks where the window sends it.
fn name(request: &Request) -> &'static str {
    macro_rules! names {
        ($($name:ident),*) => { match request { $(Request::$name { .. } => stringify!($name)),* } };
    }
    names!(
        State,
        Texts,
        Begin,
        FindGames,
        ChooseGame,
        Library,
        Sceneries,
        Scenery,
        Timetable,
        Document,
        Vehicles,
        Vehicle,
        Picture,
        AddCar,
        CoupleTrain,
        TurnTrain,
        CheckTrain,
        SavedTrains,
        SaveTrain,
        RemoveTrain,
        Addons,
        InspectAddon,
        InstallAddon,
        EnableAddon,
        OrderAddons,
        UninstallAddon,
        RollBackAddon,
        DropOldAddon,
        CheckAddon,
        Play,
        Preview,
        ClassicPlan,
        ClassicApply,
        ClassicUndo,
        ClassicPlay,
        Settings,
        ChangeSetting,
        ResetSetting,
        SetRealism,
        SuggestSettings,
        ImportSettings,
        SearchSettings,
        Keys,
        ChangeKeys,
        Profile,
        SetName,
        SetAvatar,
        RemoveDrive,
        ExportDrives,
        Servers,
        AddServer,
        RemoveServer,
        ImportServers,
        ExportServers,
        LookAtSession,
        Hardware,
        Diagnose,
        Repair,
        Report,
        LastLog
    )
}

fn sources(folder: &Path, code: &mut String) {
    for entry in std::fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            // what answers isn't what asks
            if !path.ends_with("invented") {
                sources(&path, code);
            }
        } else {
            let text = std::fs::read_to_string(&path).unwrap();
            code.push_str(text.split("#[cfg(test)]").next().unwrap_or_default());
        }
    }
}

#[test]
fn every_request_is_sent_from_somewhere() {
    assert_eq!(name(&Request::State {}), "State");
    let this = include_str!("requests.rs");
    let list = this
        .split("names!(")
        .nth(1)
        .and_then(|rest| rest.split(')').next())
        .unwrap();
    let names: Vec<_> = list
        .split(',')
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .collect();
    assert!(names.len() >= 60, "{}", names.len());

    let mut code = String::new();
    sources(&Path::new(env!("CARGO_MANIFEST_DIR")).join("src"), &mut code);
    let sent = |name: &str| {
        code.match_indices(&format!("Request::{name}"))
            .any(|(at, found)| !code[at + found.len()..].starts_with(|next: char| next.is_alphanumeric()))
    };
    let unsent: Vec<_> = names.into_iter().filter(|name| !sent(name)).collect();
    // the texts of the window are its own; those of the launcher come inside its answers
    assert_eq!(unsent, ["Texts"]);
}
