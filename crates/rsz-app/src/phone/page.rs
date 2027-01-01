// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): application/phonepage.cpp, application/phoneawake.h, application/timetablesnapshot.cpp, application/timetablecardjson.cpp, lang/phone_pl.po
//! The HTML page served to a phone or tablet browser, plus the JSON snapshots of the timetable, its SKSRJ card, and live train state.

use rsz_ai::service::minutes_between;
use rsz_launcher_core::text::Language;
use rsz_scenery::timetable::{Card, CardElement, Clock, Shape, station_caption};
use serde_json::{Value, json};

use crate::world::running::facts::service::{AtStation, ServiceFacts};

/// TweetNaCl.js (public domain, its notice stands at the top of the file), embedded directly into the page so no external script is ever fetched.
const NACL_SCRIPT: &str = include_str!("nacl.min.js");

/// One second of silent black MP4 video (base64), used to keep a mobile screen awake over plain HTTP when Wake Lock API is unavailable.
const AWAKE_CLIP: &str = concat!(
    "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AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAADohEAHoPRv6gAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA",
    "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA8IRAB6D0b+oAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAOCEQAeg9G/qAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAADghEAHoPRv6gAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA6IRAB6D0b+oAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAPCEQAeg9G/qAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAADkhEAHoPRv6gAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA9IRAB6D0b+oAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAOyEQAeg9G/qAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAADghEAHoPRv6gAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA8IRAB6D0b+oAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAOyEQAeg9G/qAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAADohEAHoPRv6gAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA",
    "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA8IRAB6D0b+oAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAPyEQAeg9G/qAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAD4hEAHoPRv6gAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA9IRAB6D0b+oAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAOSEQAeg9G/qAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAD8hEAHoPRv6gAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA6IRAB6D0b+oAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAPSEQAeg9G/qAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAADkhEAHoPRv6gAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA/IRAB6D0b+oAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAOCEQAeg9G/qAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAADshEAHoPRv6gAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA",
    "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA5IRAB6D0b+oAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAOiEQAeg9G/qAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAD0hEAHoPRv6gAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA4IRAB6D0b+oAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAPyEQAeg9G/qAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAADwhEAHoPRv6gAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA6IRAB6D0b+oAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAPCEQAeg9G/qAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAD0hEAHoPRv6gAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA+IRAB6D0b+oAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAOSEQAeg9G/qAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAADoh",
    "EAHoPRv6gAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA9IRAB6D0b+oAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAOCEQAeg9G/qAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAADwhEAHoPRv6gAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA+IRAB6D0b+oAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAOyEQAeg9G/qAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAD4hEAHoPRv6gAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA4IRAB6D0b+oAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAPCEQAeg9G/qAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAD4hEAHoPRv6gAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA8AAAATG1mcmEAAAA0dGZyYQEAAAAAAAABAAAAPwAAAAEAAAAAAAAAAAAAAAAAAATdAAAAAQAAAAEAAAABAAAAEG1mcm8AAAAAAAAATA==",
);

const PAGE_HEAD: &str = r##"<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1, viewport-fit=cover">
<!-- added to the home screen it opens without the bars of the browser, the only full screen an iPhone has -->
<meta name="apple-mobile-web-app-capable" content="yes">
<meta name="mobile-web-app-capable" content="yes">
<meta name="apple-mobile-web-app-status-bar-style" content="black">
<meta name="apple-mobile-web-app-title" content="RuSzyna">
<title>RuSzyna</title>
<link rel="icon" href="data:,">
<style>
:root { --paper:#fff; --ink:#111; --soft:#666; --line:#ccc; --now:#dfe3ea; --stopped:#ffd8a0; }
body.night { --paper:#16181c; --ink:#ebebe6; --soft:#9a9a95; --line:#3a3d44; --now:#2c323d; --stopped:#5a4320; }
* { box-sizing:border-box; }
body { margin:0; background:var(--paper); color:var(--ink); font:16px system-ui, sans-serif; }
header { position:sticky; top:0; background:var(--paper); border-bottom:1px solid var(--line); z-index:1;
  padding:max(6px, env(safe-area-inset-top)) 10px 6px; }
#top { display:flex; justify-content:space-between; gap:8px; align-items:baseline; }
#train { font-weight:600; }
#clock { font:600 24px ui-monospace, monospace; }
#relation, #offline { color:var(--soft); font-size:14px; }
#offline { color:#c0392b; }
nav { display:flex; flex-wrap:wrap; gap:6px; margin-top:6px; white-space:nowrap; }
button { font:14px system-ui, sans-serif; color:var(--ink); background:transparent; border:1px solid var(--line); border-radius:6px; padding:6px 10px; }
button.on { background:var(--now); }
#status { display:flex; gap:12px; align-items:center; margin-top:8px; }
#gem { width:22px; height:36px; flex:none; clip-path:polygon(50% 0, 100% 50%, 50% 100%, 0 50%); }
.good { background:linear-gradient(135deg, #8dff7a 0 50%, #1f9d2c 50%); }
.bad { background:linear-gradient(135deg, #ff8a7a 0 50%, #c0271b 50%); }
#next { font-weight:600; }
#due { font-size:14px; color:var(--soft); }
.dot { display:inline-block; width:10px; height:10px; border-radius:50%; margin-right:6px; }
[hidden] { display:none !important; }
table { width:100%; border-collapse:collapse; }
th, td { padding:6px 8px; border-bottom:1px solid var(--line); text-align:left; vertical-align:top; }
th { color:var(--soft); font-weight:400; font-size:13px; }
td.num { font-family:ui-monospace, monospace; white-space:nowrap; }
small { color:var(--soft); display:block; }
tr.now { background:var(--now); }
tr.stopped { background:var(--stopped); }
svg { display:block; width:100%; height:auto; background:#fff; margin:0 auto; max-width:900px; }
body.night svg { filter:invert(0.9) hue-rotate(180deg); }
/* as on paper: flat, black on white, ruled, nothing lit up */
body.paper { --paper:#fbfaf4; --ink:#111; --soft:#333; --line:#111; font-family:Georgia, "Times New Roman", serif; }
body.paper table { border:2px solid var(--line); }
body.paper th, body.paper td { border:1px solid var(--line); padding:3px 5px; color:var(--ink); }
body.paper th { text-align:center; font-size:12px; }
body.paper td.num { font-family:inherit; text-align:center; font-size:17px; }
body.paper small { color:var(--soft); font-weight:400; }
body.paper td.stop { font-weight:700; }
body.paper button { border-radius:0; font-family:inherit; }
/* a screen of the cab: one thin strip of choices, the rest is the picture, on black */
body.screen { --paper:#000; --ink:#ebebe6; --soft:#9a9a95; --line:#3a3d44; --now:#2c323d; }
body.screen #relation, body.screen #train { display:none; }
body.screen header { display:flex; flex-wrap:wrap; align-items:center; gap:4px 8px; padding:4px 8px; }
body.screen #top { order:2; margin-left:auto; }
body.screen #clock { font-size:18px; }
body.screen nav, body.screen #pages { margin:0; }
body.screen #screens { order:3; flex-basis:100%; }
#hint { margin:4px 0 0; font-size:13px; color:var(--soft); flex-basis:100%; order:4; }
#screens { display:flex; gap:6px; overflow-x:auto; white-space:nowrap; scrollbar-width:none; }
#screens button { flex:none; }
#screens button::first-letter { text-transform:uppercase; }
#picture { display:block; width:100%; height:calc(100vh - 92px); height:calc(100dvh - 92px); object-fit:contain; touch-action:pan-y; user-select:none; -webkit-user-select:none; -webkit-touch-callout:none; }
/* the picture alone, with a button to bring the rest back */
body.screen.solo header { display:none; }
#back { display:none; position:fixed; z-index:2; top:max(6px, env(safe-area-inset-top)); right:max(6px, env(safe-area-inset-right)); width:36px; height:36px; padding:0; border-radius:50%; background:#0008; color:#fff; opacity:.6; }
body.screen.solo #back { display:block; }
/* where the finger touched: grey on its way, green once the server took it, red when it was refused */
.touch { position:fixed; z-index:2; width:32px; height:32px; margin:-16px 0 0 -16px; border-radius:50%; border:2px solid #fff; background:#fff4; pointer-events:none; }
.touch.taken { background:#1f9d2c99; }
.touch.refused { background:#c0271b99; }
body.screen.solo #picture { position:fixed; inset:0; width:100%; height:100vh; height:100dvh; }
@media (orientation:landscape) and (max-height:600px) {
  body.screen #screens { order:1; flex-basis:auto; flex:1; min-width:0; }
  #picture { height:calc(100vh - 46px); height:calc(100dvh - 46px); }
}
</style>
</head>
<body class="night">
<header>
<div id="top"><span id="train"></span><span id="clock">--:--:--</span></div>
<div id="relation"></div>
<div id="offline" hidden></div>
<div id="status" hidden><div id="gem"></div><div><div id="next"></div><div id="due"></div></div></div>
<nav id="pages"><button id="tabTimetable"></button><button id="tabScreen"></button></nav>
<div id="screens" hidden></div>
<nav><button id="live"></button><button id="paper"></button><button id="night" class="on"></button><button id="follow" class="on"></button><button id="full"></button><button id="awake"></button></nav>
<p id="hint" hidden></p>
</header>
<main id="main"></main>
<button id="back">&#10005;</button>
"##;

const PAGE_SCRIPT: &str = r##"<script>
"use strict";
const svgSpace = "http://www.w3.org/2000/svg";
const byId = id => document.getElementById(id);
const measure = document.createElement("canvas").getContext("2d");
const cardFont = "Georgia, 'Times New Roman', serif";
let data = null, state = { station: 0, mark: "" }, rows = [], band = null, follow = true, shown = 0;
let view = "live", night = true;
let page = "timetable", screen = 0, screens = [], stream = null;
try {
  view = localStorage.getItem("view") === "paper" ? "paper" : "live";
  screen = Number(localStorage.getItem("screen")) || 0;
  page = localStorage.getItem("page") === "screen" ? "screen" : "timetable";
} catch (error) { /* private browsing */ }
// the address of the QR code of the game says what to show
if (location.pathname === "/rozklad") page = "timetable";
if (location.pathname === "/ekran") {
  page = "screen";
  const asked = Number(new URLSearchParams(location.search).get("n"));
  if (asked >= 1) screen = asked - 1;
}

function element(name, text, className) {
  const made = document.createElement(name);
  if (text !== undefined) made.textContent = text;
  if (className) made.className = className;
  return made;
}

function svg(name, attributes) {
  const made = document.createElementNS(svgSpace, name);
  for (const [key, value] of Object.entries(attributes)) made.setAttribute(key, value);
  return made;
}

// the size at which the text is as wide as the card has it
function cardText([, x, y, width, text, bold, color]) {
  measure.font = (bold ? "bold " : "") + "100px " + cardFont;
  const full = measure.measureText(text).width;
  const made = svg("text", { x, y, fill: color, "font-family": cardFont, "font-weight": bold ? "bold" : "normal",
                             "font-size": full > 0 ? 100 * width / full : 0 });
  made.textContent = text;
  return made;
}

function shape(item) {
  switch (item[0]) {
    case "l": return svg("line", { x1: item[1], y1: item[2], x2: item[3], y2: item[4], "stroke-width": item[5], stroke: item[6] });
    case "r": return svg("rect", { x: Math.min(item[1], item[3]), y: Math.min(item[2], item[4]),
                                   width: Math.abs(item[3] - item[1]), height: Math.abs(item[4] - item[2]), fill: item[5] });
    case "p": return svg("polygon", { points: item[1].join(" "), fill: item[2] });
    default: return cardText(item);
  }
}

function drawCard(card) {
  card.pages.forEach((page, number) => {
    const picture = svg("svg", { viewBox: "0 0 " + page.width + " " + page.height });
    if (number === 0 && view === "live") {
      band = svg("rect", { x: 0, y: 0, width: page.width, height: 0, fill: "#d8d8d8" });
      picture.appendChild(band);
    }
    for (const item of page.elements) picture.appendChild(shape(item));
    byId("main").appendChild(picture);
  });
}

function cell(row, text, className) {
  return row.appendChild(element("td", text, className));
}

function drawTable(stations) {
  const table = element("table"), head = element("tr");
  const paper = view === "paper", labels = data.labels;
  const titles = paper ? ["Vmax", labels.station, "", labels.arrival, labels.ride, labels.departure]
                       : [labels.station, labels.arrival, labels.departure, "Vmax"];
  for (const title of titles) head.appendChild(element("th", title));
  table.appendChild(head);
  let speed = null;
  for (const station of stations) {
    const row = element("tr"), vmax = station.vmax > 0 ? String(station.vmax) : "";
    // on paper the speed is written where it changes
    if (paper) { cell(row, station.vmax === speed ? "" : vmax, "num"); speed = station.vmax; }
    const name = cell(row, station.name, paper && station.arrival && station.departure ? "stop" : "");
    name.appendChild(element("small", [station.km > 0 ? station.km.toFixed(2) : "", station.ware].join(" ").trim()));
    if (paper) {
      cell(row, station.tracks === 1 ? "\u2503" : "\u2551", "num");
      cell(row, station.arrival || "|", "num");
      cell(row, station.ride, "num");
      cell(row, station.departure || "|", "num");
    } else {
      cell(row, station.arrival, "num");
      cell(row, station.departure, "num");
      cell(row, vmax, "num");
    }
    table.appendChild(row);
    rows.push(row);
  }
  byId("main").appendChild(table);
}

function remember() {
  try {
    localStorage.setItem("view", view);
    localStorage.setItem("page", page);
    localStorage.setItem("screen", screen);
  } catch (error) { /* private browsing */ }
}

function renderScreen() {
  const labels = data.labels;
  const list = byId("screens");
  list.replaceChildren();
  screens.forEach((name, number) => {
    const button = list.appendChild(element("button", name, number === screen ? "on" : ""));
    button.onclick = () => choosePicture(number);
  });
  byId("main").replaceChildren();
  if (!screens[screen]) {
    byId("main").appendChild(element("p", labels.noscreens));
    return;
  }
  const picture = byId("main").appendChild(element("img"));
  picture.id = "picture";
  if (videoOnly) makeMirror();
  picture.alt = screens[screen];
  // without it a mouse or a pen drags the image away instead of swiping
  picture.draggable = false;
  // the last image stays until the next: a screen where nothing changes sends no other
  if (shownUrl && shownScreen === screen) picture.src = shownUrl;
  // a tap is a click on the screen, a swipe goes to the next one
  let from = null;
  picture.onpointerdown = event => { from = [event.clientX, event.clientY]; };
  picture.onpointercancel = () => { from = null; };
  picture.onpointerup = event => {
    if (!from) return;
    const across = event.clientX - from[0], down = event.clientY - from[1];
    from = null;
    if (Math.abs(across) < 10 && Math.abs(down) < 10) tap(picture, event.clientX, event.clientY);
    else if (Math.abs(across) > 50 && Math.abs(across) > Math.abs(down))
      choosePicture((screen + (across < 0 ? 1 : screens.length - 1)) % screens.length);
  };
  const chosen = byId("screens").children[screen];
  if (chosen) byId("screens").scrollLeft = chosen.offsetLeft - byId("screens").offsetLeft - 40;
}

function choosePicture(number) {
  screen = number;
  remember();
  connect();
  render();
}

// a tap on the image goes to the game; beside it, on the black, it shows the picture alone or brings the rest back
function tap(picture, left, top) {
  const box = picture.getBoundingClientRect();
  const scale = Math.min(box.width / picture.naturalWidth, box.height / picture.naturalHeight);
  const width = picture.naturalWidth * scale, height = picture.naturalHeight * scale;
  const x = (left - box.left - (box.width - width) / 2) / width, y = (top - box.top - (box.height - height) / 2) / height;
  if (x >= 0 && x <= 1 && y >= 0 && y <= 1) touch(x, y, left, top);
  else document.body.classList.toggle("solo");
}

// the secret of the stream, given by the server, and the number of the touch: one heard on the network can't be sent again
let seat = "", touched = 0, sending = Promise.resolve();

// a message to the server, sealed with a nonce of its own, as the address takes it
function sealed(message) {
  const nonce = nacl.randomBytes(24);
  const box = nacl.secretbox(new TextEncoder().encode(JSON.stringify(message)), nonce, key);
  return [...nonce, ...box].map(byte => byte.toString(16).padStart(2, "0")).join("");
}

function touch(x, y, left, top) {
  const mark = document.body.appendChild(element("div", "", "touch"));
  mark.style.left = left + "px";
  mark.style.top = top + "px";
  const end = taken => {
    mark.classList.add(taken ? "taken" : "refused");
    setTimeout(() => mark.remove(), 400);
  };
  if (!key || !seat || state.outside || state.paused) { end(false); return; }
  const message = sealed({ seat, n: ++touched, screen, x, y });
  // one after another, in the order of their numbers. one a slow network kept for a second is let go: it would come to the
  // cab long after the finger
  const made = performance.now(), given = new AbortController();
  setTimeout(() => given.abort(), 1000);
  sending = sending.then(() => performance.now() - made < 1000 &&
      fetch("/touch?t=" + token + "&m=" + message, { method: "POST", signal: given.signal }))
    .then(response => end(response && response.ok), () => end(false));
}

// one image is loaded at a time: over a slow network a newer one would cancel it, and none would ever show
let loading = false, newest = null;
let shownUrl = "", shownScreen = -1;

function loadNewest() {
  if (loading || !newest || !byId("picture")) return;
  loading = true;
  const wanted = newest;
  newest = null;
  // tried again a few times: a screen where nothing changes sends no other image
  const failed = () => {
    loading = false;
    if (!newest && wanted.id === screen && ++wanted.tries < 5) newest = wanted;
    setTimeout(loadNewest, 500);
  };
  fetch("/screen/" + wanted.id + ".jpg?v=" + wanted.v + "&t=" + token).then(response => response.ok ? response.arrayBuffer() : null).then(received => {
    const bytes = received && unseal(new Uint8Array(received));
    if (!bytes) { failed(); return; }
    const made = URL.createObjectURL(new Blob([bytes], { type: "image/jpeg" }));
    const loaded = new Image();
    loaded.onload = () => {
      loading = false;
      if (wanted.id === screen) showImage(made, wanted.id);
      else URL.revokeObjectURL(made);
      loadNewest();
    };
    loaded.onerror = () => { URL.revokeObjectURL(made); failed(); };
    loaded.src = made;
  }).catch(failed);
}

// on the picture the page has now: it may have been drawn anew while the image was on its way
function showImage(address, number) {
  const before = shownUrl, picture = byId("picture");
  shownUrl = address;
  shownScreen = number;
  if (picture) {
    picture.onload = drawMirror;
    picture.src = address;
  }
  if (before) URL.revokeObjectURL(before);
}

function showFrame(frame) {
  if (frame.id !== screen) return;
  newest = { id: frame.id, v: frame.v, tries: 0 };
  loadNewest();
}

function render() {
  if (!data) return;
  const labels = data.labels, live = view === "live";
  rows = []; band = null; shown = 0;
  byId("main").replaceChildren();
  document.documentElement.lang = labels.lang;
  const screenPage = page === "screen";
  document.body.classList.toggle("screen", screenPage);
  if (!screenPage) document.body.classList.remove("solo");
  document.body.classList.toggle("paper", !screenPage && !live);
  document.body.classList.toggle("night", !screenPage && live && night);
  byId("tabTimetable").textContent = labels.title;
  byId("tabScreen").textContent = labels.screens;
  byId("tabTimetable").classList.toggle("on", !screenPage);
  byId("tabScreen").classList.toggle("on", screenPage);
  byId("screens").hidden = !screenPage;
  byId("full").textContent = labels.fullscreen;
  byId("awake").textContent = labels.awake;
  showNote();
  byId("live").hidden = byId("paper").hidden = screenPage;
  byId("train").textContent = [data.category, data.train === "none" ? "" : data.train].join(" ").trim() || labels.title;
  byId("relation").textContent = data.relation || "";
  for (const name of ["live", "paper", "night", "follow"]) byId(name).textContent = labels[name];
  byId("live").classList.toggle("on", live);
  byId("paper").classList.toggle("on", !live);
  byId("night").hidden = byId("follow").hidden = screenPage || !live;
  if (screenPage) {
    byId("status").hidden = true;
    renderScreen();
    return;
  }
  if (data.card) drawCard(data.card);
  else if (data.stations.length) drawTable(data.stations);
  else byId("main").appendChild(element("p", labels.none));
  showState(state);
}

function showTimetable(received) {
  // the same comes again with every connection: drawn anew, the buttons would go from under the finger
  if (!received.labels || JSON.stringify(received) === JSON.stringify(data)) return;
  data = received;
  render();
}

function showStatus() {
  const station = data.stations[state.station - 1];
  byId("status").hidden = view !== "live" || !station;
  if (byId("status").hidden) return;
  const labels = data.labels;
  byId("next").textContent = (state.mark === "stopped" ? labels.here : labels.next) + ": " + station.name;
  byId("gem").hidden = state.due === undefined;
  byId("gem").className = state.late ? "bad" : "good";
  byId("due").textContent = state.due === undefined ? "" :
    (state.departing ? labels.departure : labels.arrival) + " " + state.due + " \u00b7 " +
    (state.late ? labels.late : labels.ontime) + " " + state.minutes + " " + labels.minutes;
}

function scrollToStation(target) {
  const top = target.getBoundingClientRect().top + window.scrollY;
  window.scrollTo({ top: Math.max(0, top - window.innerHeight * 0.3), behavior: "smooth" });
}

function showState(received) {
  if (received.time === undefined) return;
  state = received;
  byId("clock").textContent = state.time;
  showNote();
  if (!data || page === "screen") return;
  showStatus();
  if (view !== "live") return;
  let target = null;
  rows.forEach((row, index) => {
    const now = index + 1 === state.station;
    row.className = now ? (state.mark || "now") : "";
    const name = row.firstElementChild;
    if (name.firstElementChild && name.firstElementChild.className.startsWith("dot")) name.firstElementChild.remove();
    if (now) {
      target = row;
      if (state.due !== undefined) name.prepend(element("span", "", "dot " + (state.late ? "bad" : "good")));
    }
  });
  if (band) {
    const row = data.card.rows[state.station] || [0, 0];
    band.setAttribute("y", row[0]);
    band.setAttribute("height", Math.max(0, row[1] - row[0]));
    band.setAttribute("fill", state.due === undefined ? "#cfd6e4" : state.late ? "#ffb4ab" : "#b6efb0");
    if (row[1] > row[0]) target = band;
  }
  if (follow && target && state.station !== shown) {
    shown = state.station;
    scrollToStation(target);
  }
}

function choose(chosen) {
  view = chosen;
  remember();
  window.scrollTo(0, 0);
  render();
}

byId("live").onclick = () => choose("live");
byId("paper").onclick = () => choose("paper");
byId("night").onclick = event => { night = !night; event.target.classList.toggle("on", night); render(); };
byId("follow").onclick = event => { follow = event.target.classList.toggle("on"); shown = 0; showState(state); };
// the secret of this run, from the address of the QR code; every request carries it
const token = new URLSearchParams(location.search).get("t") || "";

// the key of this run, after the '#' of the address of the QR code; a browser keeps that part to itself
const keyText = new URLSearchParams(location.hash.slice(1)).get("k") || "";
const key = /^[0-9a-f]{64}$/.test(keyText) ? Uint8Array.from(keyText.match(/../g), pair => parseInt(pair, 16)) : null;

// what the server sealed: 24 bytes of nonce, then the box. null when it isn't for this key
function unseal(sealed) {
  return key && sealed.length > 24 ? nacl.secretbox.open(sealed.subarray(24), sealed.subarray(0, 24), key) : null;
}

// the data of an event of the stream, null when it can't be read
function read(event) {
  const bytes = unseal(Uint8Array.from(atob(event.data), c => c.charCodeAt(0)));
  unread = !bytes;
  if (unread) { showNote(); return null; }
  return JSON.parse(new TextDecoder().decode(bytes));
}

// an iPhone gives the whole screen to a video alone, as for any film. there the monitor looked at is drawn on a canvas
// and played as a live video, kept ready so that the touch of the button can open it at once
const videoOnly = !document.documentElement.requestFullscreen && !document.documentElement.webkitRequestFullscreen &&
  "webkitEnterFullscreen" in HTMLVideoElement.prototype;
let mirror = null;

function drawMirror() {
  const picture = byId("picture");
  if (!mirror || !picture || !picture.naturalWidth) return;
  const canvas = mirror.canvas;
  if (canvas.width !== picture.naturalWidth || canvas.height !== picture.naturalHeight) {
    canvas.width = picture.naturalWidth;
    canvas.height = picture.naturalHeight;
  }
  canvas.getContext("2d").drawImage(picture, 0, 0);
}

function makeMirror() {
  if (mirror) return;
  const canvas = document.createElement("canvas"), video = document.createElement("video");
  canvas.getContext("2d");
  video.muted = true;
  video.setAttribute("playsinline", "");
  // on the page but out of sight: a video which isn't there can't be opened
  video.style.cssText = canvas.style.cssText = "position:fixed; left:0; bottom:0; width:2px; height:2px; opacity:0.01; pointer-events:none";
  document.body.append(canvas, video);
  video.srcObject = canvas.captureStream();
  // leaving the player pauses the video
  video.addEventListener("webkitendfullscreen", () => video.play().catch(() => {}));
  mirror = { canvas, video };
  // a stream has frames only while the canvas is drawn on
  setInterval(drawMirror, 200);
  video.play().catch(() => {});
}

// the bars of the browser stay otherwise; they go when the page is opened from the home screen
byId("full").onclick = () => {
  if (videoOnly && page === "screen" && mirror && byId("picture")) {
    drawMirror();
    mirror.video.play().catch(() => {});
    mirror.video.webkitEnterFullscreen();
    return;
  }
  const root = document.documentElement;
  const enter = root.requestFullscreen || root.webkitRequestFullscreen;
  const leave = document.exitFullscreen || document.webkitExitFullscreen;
  if (document.fullscreenElement || document.webkitFullscreenElement) { leave.call(document); return; }
  if (page === "screen") document.body.classList.add("solo");
  if (enter) enter.call(root);
  else if (!navigator.standalone && data) {
    // shown where it can be read: the picture alone hides it
    document.body.classList.remove("solo");
    byId("hint").textContent = data.labels.install;
    byId("hint").hidden = !byId("hint").hidden;
  }
};

byId("back").onclick = () => {
  document.body.classList.remove("solo");
  const leave = document.exitFullscreen || document.webkitExitFullscreen;
  if (document.fullscreenElement || document.webkitFullscreenElement) leave.call(document);
};

// the screen kept on: the wake lock of the browser where it gives one (https and localhost only), a looping video otherwise.
// either starts only from a touch
let awake = true, lock = null, asking = false, clip = null;
try { awake = localStorage.getItem("awake") !== "no"; } catch (error) { /* private browsing */ }

function keepAwake() {
  byId("awake").classList.toggle("on", awake);
  if (!awake) {
    if (lock) lock.release();
    lock = null;
    if (clip) clip.pause();
    return;
  }
  if (navigator.wakeLock) {
    if (lock || asking) return;
    asking = true;
    navigator.wakeLock.request("screen").then(made => {
      asking = false;
      // switched off meanwhile
      if (!awake) { made.release(); return; }
      lock = made;
      made.addEventListener("release", () => lock = null);
    }).catch(() => { asking = false; });
    return;
  }
  if (!clip) {
    clip = document.createElement("video");
    clip.setAttribute("playsinline", "");
    clip.src = "data:video/mp4;base64," + awakeClip;
    // jumping back before the end: a video which loops by itself may not count
    clip.ontimeupdate = () => { if (clip.currentTime > 0.6) clip.currentTime = Math.random() * 0.2; };
    clip.onended = () => clip.play().catch(() => {});
  }
  clip.play().catch(() => {});
}

byId("awake").onclick = event => {
  event.stopPropagation();
  awake = !awake;
  try { localStorage.setItem("awake", awake ? "yes" : "no"); } catch (error) { /* private browsing */ }
  keepAwake();
};
byId("awake").classList.toggle("on", awake);
document.addEventListener("click", keepAwake);
document.addEventListener("pointerup", keepAwake);

// what stands in the way, the worst first: no key of this run, no room, no connection, screens which stand still
let unread = false, full = "", lost = false;

function showNote() {
  const labels = data ? data.labels : {};
  const note = unread ? scanAgain : full || (lost ? labels.offline : page === "screen" && state.outside ? labels.outside : "") || "";
  byId("offline").textContent = note;
  byId("offline").hidden = !note;
}

// the name of this page, new at every load: coming back it takes the place it had, not another of the three
const me = Array.from(crypto.getRandomValues(new Uint8Array(8)), byte => byte.toString(16).padStart(2, "0")).join("");

// the stream of changes, with the images of the screen being looked at

function connect() {
  if (stream) stream.close();
  full = "";
  seat = "";
  if (!key) { unread = true; showNote(); return; }
  // sealed, as the token alone may be heard on the network; each such message opens one stream
  stream = new EventSource("/events?t=" + token + "&m=" + sealed({ watch: me, screen: page === "screen" ? screen : null }));
  // three devices already watch this one: said instead of a lost connection, and asked again after a while
  stream.addEventListener("full", event => { full = read(event) || ""; showNote(); });
  stream.addEventListener("seat", event => { seat = read(event) || ""; });
  stream.addEventListener("timetable", event => { const received = read(event); if (received) showTimetable(received); });
  stream.addEventListener("state", event => {
    const received = read(event);
    if (!received) return;
    full = "";
    lost = false;
    showState(received);
  });
  stream.addEventListener("screens", event => {
    const received = read(event);
    if (!received) return;
    const changed = JSON.stringify(received) !== JSON.stringify(screens);
    screens = received;
    if (changed) shownScreen = -1;
    if (page !== "screen") return;
    // a vehicle with fewer screens than the one before
    if (screens.length && !screens[screen]) choosePicture(0);
    else if (changed) render();
  });
  stream.addEventListener("frame", event => { const received = read(event); if (received) showFrame(received); });
  const opened = stream;
  stream.onerror = () => {
    lost = true;
    showNote();
    // the browser would ask again by itself, but with the message which is used up
    const refused = opened.readyState === EventSource.CLOSED;
    opened.close();
    setTimeout(() => { if (stream === opened) reconnect(refused); }, full ? 5000 : 2000);
  };
}

// after a break. to a simulator started anew the token of this page means nothing; when only the stream was refused, the key is wrong
function reconnect(refused) {
  fetch("/screen/none.jpg?t=" + token).then(response => {
    if (response.status !== 403) {
      if (refused) { unread = true; showNote(); }
      connect();
      return;
    }
    unread = true;
    showNote();
  }, () => connect());
}

function openPage(chosen) {
  page = chosen;
  remember();
  window.scrollTo(0, 0);
  connect();
  render();
}

byId("tabTimetable").onclick = () => openPage("timetable");
byId("tabScreen").onclick = () => openPage("screen");
connect();
</script>
</body>
</html>
"##;

/// Builds the self-contained HTML page served to a phone or tablet. `scan_again` is escaped so no translation can break out of `<script>`.
pub fn phone_page(scan_again: &str) -> String {
    let escaped = serde_json::to_string(scan_again)
        .unwrap_or_else(|_| "\"\"".to_owned())
        .replace('<', "\\u003c");
    let mut page = String::with_capacity(
        PAGE_HEAD.len() + AWAKE_CLIP.len() + NACL_SCRIPT.len() + PAGE_SCRIPT.len() + escaped.len() + 128,
    );
    page.push_str(PAGE_HEAD);
    page.push_str("<script>const awakeClip = \"");
    page.push_str(AWAKE_CLIP);
    page.push_str("\";</script>\n<script>");
    page.push_str(NACL_SCRIPT);
    page.push_str("</script>\n<script>const scanAgain = ");
    page.push_str(&escaped);
    page.push_str(";</script>\n");
    page.push_str(PAGE_SCRIPT);
    page
}

/// The text shown on the phone when the server's key or token changed (new run).
pub fn scan_again_text(language: Language) -> &'static str {
    match language {
        Language::Polish => "Zeskanuj jeszcze raz kod QR pokazany przez symulator.",
        Language::English => "Scan the QR code shown by the simulator again.",
    }
}

/// The JSON string sent in the `full` SSE event when three devices already watch a screen or the timetable.
pub fn full_note_json(language: Language) -> String {
    let text = match language {
        Language::Polish => "Trzy urządzenia już to oglądają. Wybierz inny ekran albo poczekaj.",
        Language::English => "Three devices already watch this. Pick another screen or wait.",
    };
    serde_json::to_string(text).unwrap_or_else(|_| "\"full\"".to_owned())
}

/// The labels embedded in the timetable JSON, translated according to `language` (matching `lang/phone_pl.po`).
fn labels(language: Language) -> Value {
    match language {
        Language::Polish => json!({
            "lang": "pl",
            "title": "Rozkład jazdy",
            "screens": "Ekrany",
            "noscreens": "Ten pojazd nie ma ekranów.",
            "station": "Stacja",
            "arrival": "Przyjazd",
            "departure": "Odjazd",
            "ride": "Czas jazdy",
            "live": "Na żywo",
            "paper": "Papierowy",
            "night": "Tryb nocny",
            "follow": "Śledź",
            "fullscreen": "Pełny ekran",
            "awake": "Nie wygaszaj",
            "install": "Na iPhonie: Udostępnij, potem Do ekranu początkowego, a strona otworzy się bez pasków przeglądarki.",
            "next": "Następna stacja",
            "here": "Na stacji",
            "ontime": "w porządku, zostało",
            "late": "spóźnienie",
            "minutes": "min",
            "none": "(brak rozkładu)",
            "offline": "Utracono połączenie",
            "outside": "Kamera jest poza kabiną: ekrany stoją."
        }),
        Language::English => json!({
            "lang": "en",
            "title": "Timetable",
            "screens": "Screens",
            "noscreens": "This vehicle has no screens.",
            "station": "Station",
            "arrival": "Arrival",
            "departure": "Departure",
            "ride": "Ride",
            "live": "Live view",
            "paper": "Paper view",
            "night": "Night mode",
            "follow": "Follow",
            "fullscreen": "Full screen",
            "awake": "Keep screen on",
            "install": "On an iPhone: Share, then Add to Home Screen, to open this without the bars of the browser.",
            "next": "Next station",
            "here": "At the station",
            "ontime": "on time, still",
            "late": "late by",
            "minutes": "min",
            "none": "(no timetable)",
            "offline": "Connection lost",
            "outside": "The camera is outside the cab: its screens stand still."
        }),
    }
}

/// Minutes with their tenths as a small digit above, as the timetables have them (`to_minutes_str`). A hundredth of a minute is given for
/// the error of the float: 3.99 is 4 minutes.
fn minutes_text(minutes: f64) -> (u64, &'static str) {
    const TENTHS: [&str; 10] = ["", "¹", "²", "³", "⁴", "⁵", "⁶", "⁷", "⁸", "⁹"];
    let time = if minutes > 0.0 { minutes.min(1e9) } else { 0.0 };
    let tenths = (time * 10.0 + 0.1).floor() as u64;
    (tenths / 10, TENTHS[(tenths % 10) as usize])
}

/// A time of the timetable (`timeOf`), empty without one.
fn time_of(clock: Option<Clock>) -> String {
    let Some(clock) = clock.filter(|clock| clock.hour >= 0) else {
        return String::new();
    };
    let (minutes, tenths) = minutes_text(f64::from(clock.minute));
    format!("{:02}:{minutes:02}{tenths}", clock.hour)
}

/// The time of the ride to a stop (`rideOf`, `TTrainParameters::RideMinutes`): half a minute less to one the train only passes. Empty for
/// the first one.
fn ride_of(stops: &[rsz_scenery::timetable::Stop], index: usize) -> String {
    let Some(previous) = index.checked_sub(1).and_then(|before| stops[before].departure) else {
        return String::new();
    };
    let since = |then| minutes_between(f64::from(previous.hour), f64::from(previous.minute), then);
    let stop = &stops[index];
    let ride = match (stop.arrival, stop.departure) {
        _ if previous.hour < 0 => return String::new(),
        (Some(arrival), _) if arrival.hour >= 0 => since(Some(arrival)),
        (_, Some(departure)) if departure.hour >= 0 => since(Some(departure)) - 0.5,
        _ => return String::new(),
    };
    let (minutes, tenths) = minutes_text(ride);
    format!("{minutes}{tenths}")
}

fn card_element_json(element: &CardElement) -> Value {
    let [r, g, b] = element.colour;
    let color = format!("#{r:02x}{g:02x}{b:02x}");
    match &element.shape {
        Shape::Line { ends, width } => {
            json!(["l", ends[0][0], ends[0][1], ends[1][0], ends[1][1], *width, color])
        }
        Shape::Rectangle { corners } => json!([
            "r",
            corners[0][0],
            corners[0][1],
            corners[1][0],
            corners[1][1],
            color
        ]),
        Shape::Polygon { points } => {
            let flat: Vec<f32> = points.iter().flat_map(|p| *p).collect();
            json!(["p", flat, color])
        }
        Shape::Text {
            start,
            width,
            bold,
            text,
            ..
        } => json!(["t", start[0], start[1], *width, text, *bold, color]),
    }
}

/// Serializes an SKSRJ [`Card`] as one-line JSON for the phone page (`timetable::CardJson`).
///
/// Note: `rsz_scenery::timetable::Card::rows` is 0-indexed while the phone page indexes `card.rows[state.station]` with 1-based station
/// numbers, so a leading `[0.0, 0.0]` entry is prepended.
pub fn card_json(card: &Card) -> String {
    let pages: Vec<Value> = card
        .pages
        .iter()
        .map(|page| {
            let elements: Vec<Value> = page.elements.iter().map(card_element_json).collect();
            json!({
                "elements": elements,
                "height": page.height,
                "width": page.width,
            })
        })
        .collect();
    let mut rows: Vec<[f32; 2]> = Vec::with_capacity(card.rows.len() + 1);
    rows.push([0.0, 0.0]);
    rows.extend_from_slice(&card.rows);
    json!({ "pages": pages, "rows": rows }).to_string()
}

/// Builds the one-line timetable JSON for the phone page (`timetable_snapshot::Timetable`). `cached_card` may supply pre-serialized
/// [`card_json`] to avoid re-serializing thousands of SVG elements every 500 ms.
pub fn timetable_json(facts: Option<&ServiceFacts>, language: Language, cached_card: Option<&str>) -> String {
    let mut result = serde_json::Map::new();
    result.insert("labels".to_owned(), labels(language));
    let Some(facts) = facts else {
        result.insert("stations".to_owned(), Value::Array(Vec::new()));
        return Value::Object(result).to_string();
    };
    let table = &facts.timetable;
    let from = station_caption(&table.from.written);
    let to = station_caption(&table.to.written);
    let relation = if !from.is_empty() && !to.is_empty() {
        format!("{from} - {to}")
    } else {
        String::new()
    };
    let train_name = if table.train.is_empty() {
        "none"
    } else {
        &table.train
    };
    result.insert("train".to_owned(), Value::String(train_name.to_owned()));
    result.insert("category".to_owned(), Value::String(table.category.clone()));
    result.insert("relation".to_owned(), Value::String(relation));
    let stations: Vec<Value> = table
        .stops
        .iter()
        .enumerate()
        .map(|(index, stop)| {
            json!({
                "name": station_caption(&stop.station.written),
                "ware": stop.ware,
                "km": stop.km,
                "vmax": stop.speed.unwrap_or(0.0),
                "arrival": time_of(stop.arrival),
                "departure": time_of(stop.departure),
                "ride": ride_of(&table.stops, index),
                "tracks": stop.tracks,
            })
        })
        .collect();
    result.insert("stations".to_owned(), Value::Array(stations));
    let mut text = Value::Object(result).to_string();
    if let Some(card) = cached_card.filter(|card| !card.is_empty()) {
        text.pop();
        text.push_str(",\"card\":");
        text.push_str(card);
        text.push('}');
    }
    text
}

/// Builds the one-line state JSON for the phone page (`timetable_snapshot::State`).
pub fn state_json(facts: Option<&ServiceFacts>, second_of_day: f64, outside: bool, paused: bool) -> String {
    let wrapped = second_of_day.rem_euclid(86_400.0);
    let hour = (wrapped / 3600.0).floor() as u32 % 24;
    let minute = ((wrapped / 60.0).floor() as u32) % 60;
    let second = (wrapped.floor() as u32) % 60;
    let mut result = serde_json::Map::new();
    result.insert(
        "time".to_owned(),
        Value::String(format!("{hour}:{minute:02}:{second:02}")),
    );
    result.insert("station".to_owned(), json!(0));
    result.insert("mark".to_owned(), Value::String(String::new()));
    result.insert("outside".to_owned(), json!(outside));
    result.insert("paused".to_owned(), json!(paused));

    let Some(facts) = facts else {
        return Value::Object(result).to_string();
    };
    let table = &facts.timetable;
    let station_idx = facts.next;
    let Some(stop) = table.stops.get(station_idx) else {
        return Value::Object(result).to_string();
    };
    // 1-based station index matching C++ TimeTable[StationIndex].
    result.insert("station".to_owned(), json!(station_idx + 1));

    let stopped = matches!(
        facts.at,
        AtStation::Standing | AtStation::Exchanging | AtStation::MayLeave
    );
    if stopped {
        result.insert("mark".to_owned(), Value::String("stopped".to_owned()));
    }

    let departing = stop.departure.is_some() && (stopped || stop.arrival.is_none());
    let target_clock = if departing { stop.departure } else { stop.arrival };
    let Some(clock) = target_clock.filter(|c| c.hour >= 0) else {
        return Value::Object(result).to_string();
    };
    // Positive when past scheduled time.
    let after = -minutes_between(
        f64::from(hour),
        f64::from(minute) + f64::from(second) / 60.0,
        Some(clock),
    );
    result.insert("due".to_owned(), Value::String(time_of(Some(clock))));
    result.insert("departing".to_owned(), json!(departing));
    result.insert("late".to_owned(), json!(after > 0.0));
    result.insert("minutes".to_owned(), json!(after.abs().ceil() as i32));
    Value::Object(result).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use rsz_scenery::timetable::CardPage;

    #[test]
    fn phone_page_is_whole_listens_for_all_events_and_escapes_script_text() {
        // Ported from tests/unit/test_phone_server.cpp ("phone page: whole, listening for all the server sends...")
        let page = phone_page("</script><b>\"scan\"");
        assert!(page.starts_with("<!DOCTYPE html>"));
        assert!(page.ends_with("</script>\n</body>\n</html>\n"));
        assert!(page.contains(r#"scanAgain = "\u003c/script>\u003cb>\"scan\"""#));
        for name in ["seat", "timetable", "state", "screens", "frame", "full"] {
            assert!(
                page.contains(&format!("addEventListener(\"{name}\"")),
                "missing listener for {name}"
            );
        }
        assert_eq!(
            page.matches("<script>").count(),
            page.matches("</script>").count()
        );
    }

    /// The clip is whole: its boxes follow one another to its very end, and the ones a player needs are there.
    #[test]
    fn clip_which_keeps_the_screen_on_is_whole() {
        let digit = |c: u8| match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => 0,
        };
        let clip: Vec<u8> = AWAKE_CLIP
            .as_bytes()
            .chunks(4)
            .flat_map(|four| {
                let all = four.iter().fold(0_u32, |all, &c| all << 6 | u32::from(digit(c)));
                [(all >> 16) as u8, (all >> 8) as u8, all as u8]
            })
            .collect();
        let clip = &clip[..clip.len() - AWAKE_CLIP.matches('=').count()];
        let (mut at, mut names) = (0, Vec::new());
        while at < clip.len() {
            let size = u32::from_be_bytes(clip[at..at + 4].try_into().expect("size")) as usize;
            assert!(size >= 8 && at + size <= clip.len(), "a box of {size} at {at}");
            names.push(String::from_utf8_lossy(&clip[at + 4..at + 8]).into_owned());
            at += size;
        }
        assert!(names.iter().any(|name| name == "moov") && names.iter().any(|name| name == "mdat"));
    }

    #[test]
    fn times_are_written_as_in_the_original() {
        let clock = |hour, minute| Some(Clock { hour, minute });
        assert_eq!(time_of(clock(9, 5.0)), "09:05");
        assert_eq!(time_of(clock(9, 5.5)), "09:05⁵");
        // the error of the float, and no minute 60
        assert_eq!(time_of(clock(9, 3.99)), "09:04");
        assert_eq!(time_of(clock(9, 59.96)), "09:59⁹");
        assert_eq!(time_of(clock(-1, 0.0)), "");
        assert_eq!(time_of(None), "");
        let stop = |arrival, departure| rsz_scenery::timetable::Stop {
            arrival,
            departure,
            ..Default::default()
        };
        let stops = [
            stop(None, clock(23, 58.0)),
            stop(clock(0, 3.5), clock(0, 4.0)),
            stop(None, clock(0, 10.0)),
            stop(None, None),
            stop(clock(1, 0.0), None),
        ];
        // over midnight, a stop, one only passed, no time, after one without a departure
        let rides: Vec<String> = (0..stops.len()).map(|index| ride_of(&stops, index)).collect();
        assert_eq!(rides, ["", "5⁵", "5⁵", "", ""]);
    }

    #[test]
    fn timetable_card_json_has_pages_elements_and_rows_in_place() {
        // Ported from tests/unit/test_phone_server.cpp ("timetable card: the json the page draws has the pages...")
        let line = CardElement {
            shape: Shape::Line {
                ends: [[0.0, 0.0], [5.0, 0.0]],
                width: 1.0,
            },
            colour: [0, 0, 0],
        };
        let text = CardElement {
            shape: Shape::Text {
                start: [0.0, 0.0],
                width: 0.0,
                bold: false,
                clock: false,
                text: "Koluszki".to_owned(),
            },
            colour: [255, 0, 16],
        };
        let card = Card {
            pages: vec![CardPage {
                width: 100.0,
                height: 200.0,
                header: 0.0,
                elements: vec![line, text],
            }],
            rows: vec![[10.0, 20.0]],
        };
        assert_eq!(
            card_json(&card),
            r##"{"pages":[{"elements":[["l",0.0,0.0,5.0,0.0,1.0,"#000000"],["t",0.0,0.0,0.0,"Koluszki",false,"#ff0010"]],"height":200.0,"width":100.0}],"rows":[[0.0,0.0],[10.0,20.0]]}"##
        );
    }

    #[test]
    fn timetable_and_state_json_are_valid_single_line_json() {
        let empty_tt = timetable_json(None, Language::Polish, None);
        assert!(!empty_tt.contains('\n'));
        let parsed: Value = serde_json::from_str(&empty_tt).expect("valid json");
        assert_eq!(parsed["labels"]["lang"], "pl");
        assert_eq!(parsed["labels"]["screens"], "Ekrany");

        let empty_state = state_json(None, 3665.0, true, false);
        assert!(!empty_state.contains('\n'));
        let parsed: Value = serde_json::from_str(&empty_state).expect("valid json");
        assert_eq!(parsed["time"], "1:01:05");
        assert_eq!(parsed["outside"], true);
        assert_eq!(parsed["paused"], false);
    }
}
