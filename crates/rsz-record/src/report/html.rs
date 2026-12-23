// SPDX-License-Identifier: MPL-2.0
//! The report as a page: one file without anything from outside, for the screen, light or dark, and for paper.

use super::Report;
use crate::drive::RULES;

const STYLE: &str = "\
:root{color-scheme:light dark;--page:#fff;--ink:#191919;--soft:#626262;--rule:#dedede;--speed:#257de0}
@media screen and (prefers-color-scheme:dark){:root{--page:#191919;--ink:#efefef;--soft:#a3a3a3;--rule:#3a3a3a;--speed:#338ced}}
*{box-sizing:border-box}
body{background:var(--page);color:var(--ink);font:15px/1.5 system-ui,'Segoe UI',sans-serif;max-width:60rem;margin:0 auto;padding:2rem 1.25rem}
h1{font-size:1.6rem;line-height:1.2;margin:0 0 1.25rem}
h2{font-size:1.1rem;margin:2rem 0 .5rem}
.top{display:flex;gap:2.5rem;flex-wrap:wrap;align-items:flex-start}
.score{flex:0 0 auto;min-width:8rem}
.score strong{display:block;font-size:3.6rem;line-height:1;font-weight:600}
.score span,.note{color:var(--soft)}
dl{display:grid;grid-template-columns:repeat(auto-fill,minmax(12rem,1fr));gap:.75rem 1.5rem;margin:0;flex:1 1 20rem}
dt{color:var(--soft);font-size:.85rem}
dd{margin:0;overflow-wrap:anywhere}
.wide{overflow-x:auto}
table{border-collapse:collapse;width:100%}
th,td{text-align:left;vertical-align:top;padding:.35rem .9rem .35rem 0;border-bottom:1px solid var(--rule)}
th{color:var(--soft);font-weight:500;font-size:.85rem}
.n{width:1%;text-align:right;font-variant-numeric:tabular-nums;white-space:nowrap}
figure{margin:2rem 0 0}
svg{display:block;width:100%;height:auto;margin-top:.5rem}
svg text{fill:var(--soft);font-size:12px}
svg .y{text-anchor:end}
svg .x{text-anchor:middle}
svg path{fill:none}
.grid{stroke:var(--rule);stroke-width:1}
path.speed{stroke:var(--speed);stroke-width:2;stroke-linejoin:round}
path.limit{stroke:var(--soft);stroke-width:1.5;stroke-dasharray:6 4}
.hit{fill:transparent}
.hit:hover{fill:var(--speed);fill-opacity:.15}
.key{color:var(--soft);margin-left:1rem;white-space:nowrap}
.key i{display:inline-block;width:1.4rem;margin-right:.4rem;vertical-align:middle;border-top:2px solid var(--speed)}
.key i.limit{border-top:2px dashed var(--soft)}
.lines p{border-bottom:1px solid var(--soft);max-width:30rem;margin:0;padding-top:2rem}
@media print{body{padding:0;max-width:none;font-size:12px}h2{break-after:avoid}tr,figure,.lines{break-inside:avoid}}
";

/// The text with the signs of HTML made harmless.
pub(super) fn escape(text: &str) -> String {
    let mut clean = String::with_capacity(text.len());
    for letter in text.chars() {
        match letter {
            '&' => clean.push_str("&amp;"),
            '<' => clean.push_str("&lt;"),
            '>' => clean.push_str("&gt;"),
            '"' => clean.push_str("&quot;"),
            '\'' => clean.push_str("&#39;"),
            letter => clean.push(letter),
        }
    }
    clean
}

/// Rows with the number of columns at the end which hold numbers.
fn table(headings: &[String], rows: &[Vec<String>], numbers: impl Fn(usize) -> bool) -> String {
    let row = |tag: &str, cells: &[String]| {
        let cells = cells.iter().enumerate().map(|(column, text)| {
            let class = if numbers(column) { " class=\"n\"" } else { "" };
            format!("<{tag}{class}>{}</{tag}>", escape(text))
        });
        format!("<tr>{}</tr>\n", cells.collect::<String>())
    };
    let body: String = rows.iter().map(|cells| row("td", cells)).collect();
    format!(
        "<div class=\"wide\"><table>\n<thead>{}</thead>\n<tbody>\n{body}</tbody></table></div>\n",
        row("th", headings)
    )
}

impl Report<'_> {
    /// The page as the text of a file.
    pub fn html(&self) -> String {
        let say = |key: &str| escape(&self.say(key));
        let title = say("report.title");
        let mut page = format!(
            "<!DOCTYPE html>\n<html lang=\"{}\">\n<head>\n<meta charset=\"utf-8\">\n\
             <meta name=\"viewport\" content=\"width=device-width,initial-scale=1\">\n<title>{title}</title>\n\
             <style>\n{STYLE}</style>\n</head>\n<body>\n<h1>{title}</h1>\n",
            self.language.code()
        );
        let score = self.score();
        page.push_str("<div class=\"top\">\n");
        page.push_str(&match &score {
            Some(score) => format!(
                "<div class=\"score\">{}<strong>{}</strong><span>{}</span></div>\n",
                say("report.score"),
                self.number(score.points, 0),
                say("report.of_100")
            ),
            None => format!(
                "<div class=\"score\">{}<br><span>{}</span></div>\n",
                say("report.score"),
                say("report.no_score")
            ),
        });
        page.push_str("<dl>\n");
        for fact in self.facts() {
            let unit = if fact.unit.is_empty() { "" } else { " " };
            page.push_str(&format!(
                "<div><dt>{}</dt><dd>{}{unit}{}</dd></div>\n",
                say(fact.key),
                escape(&fact.value),
                fact.unit
            ));
        }
        page.push_str("</dl>\n</div>\n");
        if !self.log.complete {
            page.push_str(&format!("<p class=\"note\">{}</p>\n", say("report.cut_short")));
        }
        page.push_str(&self.chart());
        if let Some(score) = score.filter(|score| !score.lost.is_empty()) {
            let rows: Vec<_> = score
                .lost
                .iter()
                .map(|lost| vec![self.say(lost.rule.key()), self.number(-lost.points, 1)])
                .collect();
            let headings = [self.say("report.rule"), self.say("report.points")];
            page.push_str(&format!(
                "<h2>{}</h2>\n{}",
                say("report.lost"),
                table(&headings, &rows, |column| column == 1)
            ));
        }
        let (headings, rows) = self.stops();
        if !rows.is_empty() {
            let headings: Vec<_> = headings.iter().map(|key| self.say(key)).collect();
            page.push_str(&format!("<h2>{}</h2>\n", say("report.stops")));
            page.push_str(&table(&headings, &rows, |column| (2..8).contains(&column)));
        }
        page.push_str(&format!("<h2>{}</h2>\n", say("report.events")));
        let (headings, rows) = self.events();
        if rows.is_empty() {
            page.push_str(&format!("<p>{}</p>\n", say("report.no_events")));
        } else {
            let headings: Vec<_> = headings.iter().map(|key| self.say(key)).collect();
            page.push_str(&table(&headings, &rows, |column| column < 2));
        }
        if self.log.events_left_out > 0 {
            let count = [("count", self.log.events_left_out.to_string())];
            let more = crate::text::text(self.language, "report.more_events", &count);
            page.push_str(&format!("<p>{}</p>\n", escape(&more)));
        }
        page.push_str(&format!("<h2>{}</h2>\n<ul>\n", say("report.rules")));
        for rule in RULES {
            page.push_str(&format!("<li>{}</li>\n", say(rule)));
        }
        page.push_str("</ul>\n");
        if self.signature_lines {
            page.push_str("<div class=\"lines\">\n");
            for key in ["report.trainee", "report.instructor", "report.remarks"] {
                page.push_str(&format!("<p>{}:</p>\n", say(key)));
            }
            page.push_str("</div>\n");
        }
        page.push_str(&format!(
            "<p class=\"note\">{}</p>\n</body>\n</html>\n",
            say("report.private")
        ));
        page
    }
}
