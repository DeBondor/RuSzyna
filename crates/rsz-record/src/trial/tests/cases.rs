// SPDX-License-Identifier: MPL-2.0

use super::*;

// ---------------------------------------------------------------- cases

const SCENERY: &str = "\
time 8:00 0 0 endtime
node -1 0 t1 track normal 100 1.435 0.15 25 20 0 flat vis
 endtrack
node -1 0 t2 track normal 100 1.435 0.25 25 20 0 flat vis
endtrack
trainset none t1 0 0 // of the scenery
node -1 0 old dynamic a b c 0 headdriver 0 enddynamic
endtrainset
FirstInit
trainset none t2 0 0 endtrainset
";

fn game(path: &str) -> Option<String> {
    Some(match path {
        "scenery/line.scn" => SCENERY.to_owned(),
        "dynamic/made/fox.fiz" => "Mass=80 Mass=80".to_owned(),
        "dynamic/made/fox.mmd" => "models: (p2).t3d".to_owned(),
        "models/house/a.t3d" => "Parent: none".to_owned(),
        _ => return None,
    })
}

#[test]
fn the_scenery_of_a_case() {
    let case = r#"{
        "description": "x", "base_scenery": "line.scn", "time": "10:34", "track_friction": 0.03,
        "track_events": { "t1": "event0 a", "t2": ["event0 b", "event1 c"] },
        "test_config": ["test.timeout 90"], "fragment": "f.scn", "timetable": "t.txt",
        "vars": { "consist": ["one {{vehicle}}", "two {{variant_v}}"], "speed": 5 },
        "vehicle_variants": [{ "name": "v", "from": "made/fox", "replace": [["Mass=80", "Mass=90"]] }],
        "file_variants": [{ "name": "h", "from": "models/house/a.t3d", "replace": [["none", "$x"]] }]
    }"#;
    let fragment = "event e {{speed}} {{file_h}} {{timetable}}\ntrainset x\n{{consist}}\nendtrainset\n";
    let beside = CaseFiles {
        fragment: Some(fragment),
        timetable: Some("rows"),
        script: None,
    };
    let case = Case::parse(case).unwrap();
    let CaseScenery { scenery, files } = case.scenery("c", &game, beside).unwrap();
    assert_eq!(scenery, "autotest_c.scn");
    let expected = "\
time 10:34 0 0 endtime
node -1 0 t1 track normal 100 1.435 0.03 25 20 0 flat vis
event0 a
 endtrack
node -1 0 t2 track normal 100 1.435 0.03 25 20 0 flat vis
event0 b
event1 c
endtrack

// ---- autotest: c ----
config
test.vehicle autotest_c
test.timeout 90
endconfig
event e 5 house\\autotest_c_h.t3d autotest_c

FirstInit

// ---- autotest: c ----
trainset x
one autotest_c
two autotest_c_v
endtrainset

";
    assert_eq!(files["scenery/autotest_c.scn"], expected);
    let others: Vec<_> = files
        .iter()
        .filter(|(path, _)| !path.ends_with(".scn"))
        .map(|(a, b)| (a.as_str(), b.as_str()))
        .collect();
    assert_eq!(
        others,
        [
            ("dynamic/made/autotest_c_v.fiz", "Mass=90 Mass=90"),
            ("dynamic/made/autotest_c_v.mmd", "models: fox.t3d"),
            ("models/house/autotest_c_h.t3d", "Parent: $x"),
            ("scenery/autotest_c.txt", "rows"),
        ]
    );
}

#[test]
fn cases_which_cant_be() {
    let make = |json: &str| {
        let case = Case::parse(json).map_err(|fault| fault.to_string())?;
        case.scenery("c", &game, CaseFiles::default())
            .map_err(|fault| fault.to_string())
    };
    let error = |json: &str| make(json).unwrap_err();
    assert!(error(r#"{"base_scenery":"line.scn","replace":[["nowhere","x"]]}"#).contains("nowhere"));
    assert!(error(r#"{"base_scenery":"line.scn","track_events":{"t9":"a"}}"#).contains("no track t9"));
    assert!(error(r#"{"base_scenery":"../../secret"}"#).contains("leads out"));
    assert!(error(r#"{"base_scenery":"other.scn"}"#).contains("other.scn"));
    assert!(error(r#"{"base_scenery":"line.scn","wrong":1}"#).contains("wrong"));
    assert!(
        error(r#"{"base_scenery":"line.scn","checks":[{"type":"log_lacks","pattern":"("}]}"#)
            .contains("read")
    );
    assert!(
        error(r#"{"base_scenery":"line.scn","physicslog":false,"checks":[{"type":"slips"}]}"#)
            .contains("slips")
    );
    let beside = CaseFiles {
        fragment: Some("{{nothing}}"),
        ..CaseFiles::default()
    };
    let case = Case::parse(r#"{"base_scenery":"line.scn","fragment":"f"}"#).unwrap();
    assert!(
        case.scenery("c", &game, beside)
            .unwrap_err()
            .to_string()
            .contains("{{nothing}}")
    );
    // the trains of the scenery stay for a case on one of them
    let mission = make(r#"{"base_scenery":"line.scn","strip_trainsets":false,"vehicle":"old"}"#).unwrap();
    assert!(mission.files["scenery/autotest_c.scn"].contains("test.vehicle old"));
    assert!(mission.files["scenery/autotest_c.scn"].contains("0 old dynamic"));
}

pub(super) fn case(rest: &str) -> Case {
    Case::parse(&format!(r#"{{"base_scenery":"line.scn"{rest}}}"#)).unwrap()
}

#[test]
fn how_a_run_was_to_end() {
    let status = |rest: &str, code: i32, line: &str| {
        let end = RunEnd {
            exit_code: Some(code),
            line,
            errors: 1,
        };
        case(rest).judge("c", &end, &Evidence::default()).status
    };
    assert_eq!(status("", 0, ""), Status::Pass);
    assert_eq!(status("", 13, ""), Status::Fail);
    assert_eq!(status(r#","duration":60"#, 12, "test: timeout ..."), Status::Pass);
    let hung = "test: timeout (exit code 12) after 1.0 s of simulation time: still running after 60 s of real time (test.wall_timeout)";
    assert_eq!(status(r#","duration":60"#, 12, hung), Status::Fail);
    assert_eq!(status(r#","expect":"wall_timeout""#, 12, hung), Status::Pass);
    assert_eq!(status(r#","xfail":"known""#, 13, ""), Status::ExpectedFailure);
    assert_eq!(status(r#","xfail":"known""#, 0, ""), Status::UnexpectedPass);
    assert_eq!(status(r#","fail_on_errors":true"#, 0, ""), Status::Fail);
    assert!(Status::ExpectedFailure.is_good() && !Status::UnexpectedPass.is_good());
    let crash = case("").judge("c", &RunEnd::default(), &Evidence::default());
    assert_eq!(crash.status, Status::Fail);
}

#[test]
fn a_case_brings_its_script_and_changes_its_scenery_for_the_snapshot() {
    let case = r#"{
        "base_scenery": "line.scn", "fragment": "f.scn", "script": "s.lua",
        "snapshot": {
            "at": 5, "until": 9, "load_ini": ["a 1"], "refused": "isn't there",
            "changes": [{ "replace": "node {{vehicle}} x", "with": "node {{vehicle}} y" }]
        }
    }"#;
    let case = Case::parse(case).unwrap();
    let beside = CaseFiles {
        fragment: Some("lua {{script}}\nnode {{vehicle}} x\n"),
        script: Some("-- nothing"),
        timetable: None,
    };
    let made = case.scenery("c", &game, beside).unwrap();
    assert_eq!(made.files["scenery/autotest_c.lua"], "-- nothing");
    let text = made.files["scenery/autotest_c.scn"].clone();
    assert!(text.contains("lua autotest_c.lua"));
    let plan = case.snapshot.unwrap();
    assert!(plan.refused.is_some() && plan.ini.is_empty() && plan.load_ini.len() == 1);
    let changed = plan.changed(text, "autotest_c").unwrap();
    assert!(changed.contains("node autotest_c y") && !changed.contains("node autotest_c x"));
    assert!(
        plan.changed(changed, "autotest_c").is_err(),
        "it isn't there any more"
    );
}
