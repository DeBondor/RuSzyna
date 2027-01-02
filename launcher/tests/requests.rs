// SPDX-License-Identifier: MPL-2.0
//! The window uses all the launcher can do.

use std::path::Path;

use rsz_launcher_core::launcher::{RecordRequest, Request};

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
        Duties,
        Photos,
        Portrait,
        Sceneries,
        Scenery,
        Timetable,
        Document,
        Vehicles,
        VehicleSeries,
        Vehicle,
        Picture,
        AddCar,
        CoupleTrain,
        TurnTrain,
        CheckTrain,
        TrainRoom,
        SavedTrains,
        SaveTrain,
        RemoveTrain,
        Saves,
        RenameSave,
        RemoveSave,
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
        CheckStart,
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
        Devices,
        ChangeDevice,
        WaitForPad,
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
        Program,
        InstallProgram,
        InspectUpdate,
        UpdateProgram,
        RollBackProgram,
        Updates,
        LookForUpdate,
        FetchUpdate,
        InstallUpdate,
        DiscordLink,
        RemoveProgram,
        LastLog
    )
}

/// The same for the requests about drives and crashes.
fn record_name(request: &RecordRequest) -> &'static str {
    macro_rules! records {
        ($($name:ident),*) => { match request { $(RecordRequest::$name { .. } => stringify!($name)),* } };
    }
    records!(
        Drive,
        Rules,
        DriveReport,
        Recordings,
        PruneRecordings,
        RemoveRecording,
        Recording,
        Crashes,
        Crash,
        SaveCrash,
        RemoveCrash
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
    assert_eq!(record_name(&RecordRequest::Rules {}), "Rules");
    let this = include_str!("requests.rs");
    let named = |list: &str| -> Vec<&str> {
        let list = this.split(list).nth(1).and_then(|rest| rest.split(')').next());
        let names = list.unwrap().split(',').map(str::trim);
        names.filter(|name| !name.is_empty()).collect()
    };
    // in two parts, so that this line isn't found in its own source
    let (requests, records) = (named(concat!(" names", "!(")), named(concat!(" records", "!(")));
    assert!(
        requests.len() >= 60 && records.len() >= 11,
        "{requests:?} {records:?}"
    );

    let mut code = String::new();
    sources(&Path::new(env!("CARGO_MANIFEST_DIR")).join("src"), &mut code);
    let unsent = |kind: &str, names: Vec<&'static str>| -> Vec<&'static str> {
        let sent = |name: &str| {
            code.match_indices(&format!("{kind}::{name}")).any(|(at, found)| {
                let whole = |next: Option<char>| next.is_none_or(|next| !next.is_alphanumeric());
                whole(code[..at].chars().next_back()) && whole(code[at + found.len()..].chars().next())
            })
        };
        names.into_iter().filter(|name| !sent(name)).collect()
    };
    // the texts of the window are its own; those of the launcher come inside its answers. The window listens to all pads at once,
    // the program without a window waits for one
    assert_eq!(unsent("Request", requests), ["Texts", "WaitForPad"]);
    assert_eq!(unsent("RecordRequest", records), [""; 0]);
}
