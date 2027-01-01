//! Calendar: what's coming, from every plugin with dates. A default plugin:
//! the Calendar view (on EventCalendar, vendored in
//! `vendor/`), and Home's week ahead.

use std::sync::OnceLock;

use async_trait::async_trait;
use chrono::{Days, SecondsFormat, Utc};
use palantarr_sdk::{
    CalendarEntry, CalendarQuery, Doc, Fill, FillContent, FillContext, FillData, FromPlugin, ListItem, Manifest,
    ParamOption, Section, Ui, View, WidgetParam, WidgetSize,
    runtime::{Plugin, PluginError, UiFile, host},
};

pub const ID: &str = "calendar";

/// How far ahead Home's list looks by default.
const WEEK: u64 = 7;

/// How many entries Home's list shows by default.
const DEFAULT_LIMIT: usize = 12;

/// How many days ahead a range (`14d`) looks: a day to a year, a week when
/// it says none.
fn range_days(spec: Option<&str>) -> u64 {
    spec.and_then(|s| s.trim().strip_suffix('d')?.parse::<u64>().ok()).map_or(WEEK, |d| d.clamp(1, 365))
}

const ICON: &str = "data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 24 24' fill='none' stroke='%238a8f98' stroke-width='2' stroke-linecap='round' stroke-linejoin='round'%3E%3Crect x='3' y='5' width='18' height='16' rx='2'/%3E%3Cpath d='M3 10h18M8 3v4M16 3v4'/%3E%3C/svg%3E";

/// The view's module: EventCalendar, its stylesheet as `EC_CSS`, then the
/// view. One file, so it loads framed or in the app alike.
fn module() -> &'static str {
    static MODULE: OnceLock<String> = OnceLock::new();
    MODULE.get_or_init(|| {
        let css = serde_json::to_string(include_str!("../vendor/event-calendar/event-calendar.min.css"))
            .expect("a string serializes");
        format!(
            "{}\nconst EC_CSS = {css};\n{}",
            include_str!("../vendor/event-calendar/event-calendar.min.js"),
            include_str!("../ui/calendar.js")
        )
    })
}

/// The calendar plugin.
#[derive(Clone)]
pub struct Calendar;

/// An app route's query value: `%`-encoded, but for what's plainly safe.
fn encode(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' | b':' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

#[async_trait]
impl Plugin for Calendar {
    fn manifest(&self) -> Manifest {
        Manifest {
            uses: vec![palantarr_sdk::uses::Use::Views],
            id: ID.into(),
            on_devices: palantarr_sdk::OnDevices::Always,
            name: "Calendar".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            views: vec![View {
                id: "calendar".into(),
                label: "Calendar".into(),
                icon: Some(ICON.into()),
                section: Section::Main,
                order: -20,
                ui: Ui { module: "calendar.js".into(), element: "palantarr-calendar".into() },
                needs: Some("browse".into()),
                by_media_type: false,
                unlisted: false,
                search_results: false,
                plugins_page: false,
                reads: vec!["calendar".into()],
            }],
            fills: vec![Fill {
                id: "week".into(),
                slot: "home.widget".into(),
                label: "Coming up".into(),
                order: 0,
                content: FillContent::List,
                needs: Some("browse".into()),
                size: Some(WidgetSize::new(6, 4).min(3, 2)),
                parameters: vec![
                    WidgetParam::select(
                        "range",
                        "Window",
                        vec![
                            ParamOption::new("", "Use Home time range (default: 7 days)"),
                            ParamOption::new("7d", "This week (7 days)"),
                            ParamOption::new("14d", "Next 2 weeks (14 days)"),
                            ParamOption::new("30d", "Next month (30 days)"),
                            ParamOption::new("90d", "Next 3 months (90 days)"),
                        ],
                    )
                    .default_value(""),
                    WidgetParam::text("media_type", "Media type filter")
                        .describe("Optional media type id (e.g. movie, series, book). Leave blank for all."),
                    WidgetParam::number("limit", "Max items").default_value(DEFAULT_LIMIT),
                ],
                uses_time_range: true,
                ..Default::default()
            }],
            docs: vec![
                Doc::operating("Calendar", "View upcoming releases and air dates as a month grid or list."),
                Doc::administering(
                    "Calendar",
                    "Merged release and air-date calendar, plus the week-ahead Home widget.",
                ),
            ],
            ..Default::default()
        }
    }

    async fn fill(&self, id: &str, context: FillContext) -> Result<FillData, PluginError> {
        if id != "week" {
            return Err(PluginError::BadRequest(format!("no fill {id}")));
        }
        let h = host().ok_or_else(|| PluginError::Upstream("not registered with a server".into()))?;
        let today = Utc::now().date_naive();
        let days = range_days(context.param("range").or(context.time_range.as_deref()));
        let media_type = context.param("media_type").map(|t| t.trim().to_ascii_lowercase()).filter(|t| !t.is_empty());
        let q = CalendarQuery { start: today, end: today + Days::new(days) };
        let cal =
            h.calendar(q, media_type.as_deref().as_slice()).await.map_err(|e| PluginError::Upstream(e.to_string()))?;
        let items = coming_up(cal.entries, context.param("limit"));
        Ok(FillData::List { items })
    }

    fn ui_file(&self, path: &str) -> Option<UiFile> {
        match path {
            "calendar.js" => Some(UiFile::module(module())),
            _ => None,
        }
    }

    palantarr_sdk::guides!();
}

/// Home's list of `entries`: the first `limit` (1 to 100, else the
/// default) by when, each linked to the Calendar with it open. A timed
/// entry's link carries its moment, so the Calendar opens on the browser's
/// own day of it; an all-day one's its day.
fn coming_up(mut entries: Vec<FromPlugin<CalendarEntry>>, limit: Option<&str>) -> Vec<ListItem> {
    let limit = limit.and_then(|s| s.trim().parse::<usize>().ok()).map_or(DEFAULT_LIMIT, |n| n.clamp(1, 100));
    entries.sort_by_key(|e| e.item.at);
    entries
        .into_iter()
        .take(limit)
        .map(|e| {
            let what = match &e.item.subtitle {
                Some(sub) => format!("{} · {sub}", e.item.label),
                None => e.item.label.clone(),
            };
            let date = if e.item.all_day {
                e.item.at.date_naive().to_string()
            } else {
                e.item.at.to_rfc3339_opts(SecondsFormat::Secs, true)
            };
            ListItem {
                link: Some(format!(
                    "#view?plugin={ID}&id=calendar&date={date}&open={}",
                    encode(&format!("{}:{}", e.plugin, e.item.id))
                )),
                title: e.item.title,
                subtitle: Some(what),
                image: e.item.image,
                at: Some(e.item.at),
                item: None,
            }
        })
        .collect()
}

#[cfg(target_arch = "wasm32")]
palantarr_sdk::export_wasm!(Calendar, Calendar);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn its_manifest_is_valid() {
        assert_eq!(Calendar.manifest().problems(), Vec::<String>::new());
    }

    #[test]
    fn its_module_carries_event_calendar_its_styles_and_the_view() {
        let m = module();
        assert!(m.starts_with("/*!\n * EventCalendar v5.18.1"));
        assert!(m.contains("const EC_CSS = \""));
        assert!(m.ends_with("customElements.define('palantarr-calendar', CalendarView);\n"));
    }

    #[test]
    fn a_range_is_days_ahead_a_week_unless_it_says_otherwise() {
        for (spec, days) in [
            (None, 7),
            (Some("7d"), 7),
            (Some("14d"), 14),
            (Some(" 30d "), 30),
            (Some("90d"), 90),
            (Some("3d"), 3),
            (Some("0d"), 1),
            (Some("1000d"), 365),
            (Some("2w"), 7),
            (Some("d"), 7),
            (Some("-3d"), 7),
            (Some(""), 7),
        ] {
            assert_eq!(range_days(spec), days, "{spec:?}");
        }
    }

    #[test]
    fn coming_up_lists_its_declared_default_and_links_each_entry_by_its_moment() {
        use chrono::TimeZone;
        use palantarr_sdk::{CalendarEntry, FromPlugin};
        let entry = |n: u32, all_day: bool| FromPlugin {
            plugin: "zines".into(),
            item: CalendarEntry {
                id: format!("z{n}"),
                title: format!("Zine {n}"),
                label: "Out".into(),
                at: Utc
                    .with_ymd_and_hms(2026, 12, 1 + n, if all_day { 0 } else { 23 }, if all_day { 0 } else { 30 }, 0)
                    .unwrap(),
                all_day,
                ..Default::default()
            },
        };
        let entries: Vec<_> = (0..20).map(|n| entry(n, n == 1)).collect();
        let declared =
            Calendar.manifest().fills[0].parameters.iter().find(|p| p.id == "limit").and_then(|p| p.default.clone());
        assert_eq!(declared, Some(serde_json::json!(DEFAULT_LIMIT)));
        assert_eq!(coming_up(entries.clone(), None).len(), DEFAULT_LIMIT);
        assert_eq!(coming_up(entries.clone(), Some("3")).len(), 3);

        let items = coming_up(entries, None);
        // A timed entry by its moment, for the browser's own day of it; an
        // all-day one by its day.
        assert_eq!(
            items[0].link.as_deref(),
            Some("#view?plugin=calendar&id=calendar&date=2026-12-01T23:30:00Z&open=zines:z0")
        );
        assert_eq!(items[1].link.as_deref(), Some("#view?plugin=calendar&id=calendar&date=2026-12-02&open=zines:z1"));
    }

    #[test]
    fn routes_carry_entry_keys_safely() {
        assert_eq!(encode("demo-books:b1"), "demo-books:b1");
        assert_eq!(encode("a b&c"), "a%20b%26c");
    }
}
