//! Everything wrong with a manifest ([`Manifest::problems`]): the server
//! refuses to register a plugin whose manifest has any.

use crate::{
    ANY_MEDIA_TYPE, API_VERSION, FillContent, FillKind, Fit, Manifest, OfferedCapability, SHELL_SLOTS, StoreBound,
    StoreIndex, Ui, ViewerOpen, cron, is_capability_name, is_event_pattern, is_https_origin, is_id,
    is_valid_frontend_slug, settings,
};

impl Manifest {
    /// The approval a plugin acting with a user's `<permission>` is asked
    /// as: `acts-with.<permission>`.
    pub const ACTS_WITH_APPROVAL: &str = "acts-with.";
    /// The approval a plugin subscribing to `<pattern>` is asked as:
    /// `hears.<pattern>`.
    pub const HEARS_APPROVAL: &str = "hears.";
    /// The approval a viewer with threads is asked as: `threads.<viewer>`.
    pub const THREADS_APPROVAL: &str = "threads.";

    /// Everything wrong with this manifest, or nothing. The server refuses
    /// to register a plugin whose manifest has problems, and says which.
    pub fn problems(&self) -> Vec<String> {
        let mut p = self.use_problems();
        self.identity_problems(&mut p);
        let mut seen = Seen::new();
        self.media_type_problems(&mut p, &mut seen);
        p.extend(self.store_indexes.iter().flat_map(StoreIndex::problems));
        p.extend(self.store_bounds.iter().flat_map(StoreBound::problems));
        self.user_collection_problems(&mut p);
        self.names_users_problems(&mut p);
        self.origin_problems(&mut p);
        self.view_problems(&mut p, &mut seen);
        self.slot_problems(&mut p, &mut seen);
        self.fill_problems(&mut p, &mut seen);
        self.declared_problems(&mut p, &mut seen);
        self.viewer_problems(&mut p, &mut seen);
        self.offer_problems(&mut p);
        self.prompt_problems(&mut p, &mut seen);
        self.need_problems(&mut p);
        self.job_problems(&mut p, &mut seen);
        self.frontend_problems(&mut p, &mut seen);
        self.program_problems(&mut p);
        self.file_set_problems(&mut p);
        p.extend(settings::problems(&self.id, &self.settings));
        p
    }

    /// Its contract version and id.
    fn identity_problems(&self, p: &mut Vec<String>) {
        if self.api_version != API_VERSION {
            p.push(format!("speaks contract {:?}; this is {API_VERSION:?}", self.api_version));
        }
        if !is_id(&self.id) {
            p.push(format!("plugin id {:?}: lower-case letters, digits and hyphens, starting with a letter", self.id));
        }
        for (i, name) in self.requires.iter().enumerate() {
            if !is_id(name) || self.requires[..i].contains(name) {
                p.push(format!("requires {name:?}: a feature's name, lower-case letters, digits and hyphens, once"));
            }
        }
        for (i, id) in self.replaces.iter().enumerate() {
            if !is_id(id) || *id == self.id || self.replaces[..i].contains(id) {
                p.push(format!("replaces {id:?}: another plugin's id, once"));
            }
        }
    }

    /// Its media types, each declared once, with its variants.
    fn media_type_problems<'a>(&'a self, p: &mut Vec<String>, seen: &mut Seen<'a>) {
        for t in &self.media_types {
            if !seen.insert(("media type", t.id.as_str())) {
                p.push(format!("media type {:?} is declared twice", t.id));
            }
            check_icon(p, &format!("media type {:?}", t.id), t.icon.as_deref());
            if let Some(by) = &t.browse_by
                && !t.fields.iter().any(|f| f.id == *by && f.filter && f.group)
            {
                p.push(format!(
                    "media type {:?}: browse_by {by:?} is none of its fields offered to filter and group by",
                    t.id
                ));
            }
            p.extend(t.tables.iter().flat_map(|table| table.problems()).map(|e| format!("media type {:?}: {e}", t.id)));
            let mut vseen = std::collections::HashSet::new();
            for v in &t.variants {
                if !is_token(&v.id) {
                    p.push(format!("media type {:?}: variant {:?} has an invalid id", t.id, v.id));
                }
                if !vseen.insert(v.id.as_str()) {
                    p.push(format!("media type {:?}: variant {:?} is declared twice", t.id, v.id));
                }
            }
        }
    }

    /// The origins it connects to and the artwork schemes it names.
    fn origin_problems(&self, p: &mut Vec<String>) {
        for o in &self.connect {
            if !is_https_origin(o) {
                p.push(format!("connect {o:?}: an https origin, https://host or https://host:port, and nothing more"));
            }
        }
        for scheme in &self.artwork_schemes {
            if !is_token(scheme) {
                p.push(format!("artwork scheme {:?} is invalid", scheme));
            }
        }
    }

    /// Its views, sidebar groups, and the groups its views go in.
    fn view_problems<'a>(&'a self, p: &mut Vec<String>, seen: &mut Seen<'a>) {
        for v in &self.views {
            let what = format!("view {:?}", v.id);
            check_id(p, seen, "view", &v.id);
            check_icon(p, &what, v.icon.as_deref());
            check_ui(p, &what, &v.ui);
            check_needs(p, &what, v.needs.as_deref());
        }
        let own_views: std::collections::HashSet<&str> = self.views.iter().map(|v| v.id.as_str()).collect();
        let mut own_groups = std::collections::HashSet::new();
        for g in &self.sidebar_groups {
            let what = format!("sidebar group {:?}", g.id);
            check_id(p, seen, "sidebar group", &g.id);
            own_groups.insert(g.id.as_str());
            if g.label.trim().is_empty() {
                p.push(format!("{what}: label must not be empty"));
            }
            check_icon(p, &what, g.icon.as_deref());
            for vid in &g.views {
                if !own_views.contains(vid.as_str()) {
                    p.push(format!("{what}: references unknown view {:?}", vid));
                }
            }
        }
        for (vid, gref) in &self.view_groups {
            if !own_views.contains(vid.as_str()) {
                p.push(format!("view_groups[{vid:?}]: references unknown view {vid:?}"));
            }
            if let Some((owner, gid)) = gref.split_once(':') {
                if !is_id(owner) || !is_id(gid) {
                    p.push(format!("view_groups[{vid:?}]: qualified group {:?} must be <plugin>:<group-id>", gref));
                }
            } else if !own_groups.contains(gref.as_str()) {
                p.push(format!("view_groups[{vid:?}]: unqualified group {:?} is not declared in sidebar_groups", gref));
            }
        }
    }

    /// Its slots, each its own and taking some kind of fill.
    fn slot_problems<'a>(&'a self, p: &mut Vec<String>, seen: &mut Seen<'a>) {
        let own = format!("{}.", self.id);
        for s in &self.slots {
            let what = format!("slot {:?}", s.id);
            if !seen.insert(("slot", s.id.as_str())) {
                p.push(format!("{what} is declared twice"));
            }
            match s.id.strip_prefix(&own) {
                Some(name) if is_id(name) => {}
                _ => p.push(format!("{what}: must be {own}<name>, the name lower-case letters, digits and hyphens")),
            }
            if s.accepts.is_empty() {
                p.push(format!("{what}: accepts no kind of fill"));
            }
        }
    }

    /// Its fills: their content, size, parameters and slot.
    fn fill_problems<'a>(&'a self, p: &mut Vec<String>, seen: &mut Seen<'a>) {
        for f in &self.fills {
            let what = format!("fill {:?}", f.id);
            check_id(p, seen, "fill", &f.id);
            match &f.content {
                FillContent::Component { ui } => check_ui(p, &what, ui),
                FillContent::Stylesheet { stylesheet } => check_stylesheet_path(p, &what, stylesheet),
                _ => {}
            }
            check_needs(p, &what, f.needs.as_deref());
            match (f.is_for_an_item(), f.media_types_for(&self.media_types).is_empty()) {
                (true, true) => p.push(format!(
                    "{what}: slot {:?} is shown for an item: name the media types it's for, or {ANY_MEDIA_TYPE:?} for any",
                    f.slot
                )),
                (false, _) if !f.media_types.is_empty() => {
                    p.push(format!("{what}: media types scope an item.* fill only, not slot {:?}", f.slot));
                }
                _ => {}
            }
            if let Some(sz) = f.size {
                if sz.w == 0 || sz.w > 12 {
                    p.push(format!("{what}: size.w {} must be between 1 and 12", sz.w));
                }
                if sz.h == 0 {
                    p.push(format!("{what}: size.h must be at least 1"));
                }
                if let (Some(mn), Some(mx)) = (sz.min_w, sz.max_w)
                    && mn > mx
                {
                    p.push(format!("{what}: size.min_w ({mn}) exceeds max_w ({mx})"));
                }
                if let (Some(mn), Some(mx)) = (sz.min_h, sz.max_h)
                    && mn > mx
                {
                    p.push(format!("{what}: size.min_h ({mn}) exceeds max_h ({mx})"));
                }
            }
            let mut param_ids = std::collections::HashSet::new();
            for param in &f.parameters {
                if !is_id(&param.id) && !param.id.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-')) {
                    p.push(format!("{what}: parameter {:?} has an invalid id", param.id));
                }
                if !param_ids.insert(param.id.as_str()) {
                    p.push(format!("{what}: parameter {:?} is declared twice", param.id));
                }
            }
            // The shell's slots say what they take; another plugin's slot is
            // checked by that plugin.
            if let Some((_, accepts)) = SHELL_SLOTS.iter().find(|(id, _)| *id == f.slot) {
                let kind = f.content.kind();
                if kind != FillKind::Unknown && !accepts.contains(&kind) {
                    p.push(format!("{what}: slot {:?} takes {accepts:?}, not {kind:?}", f.slot));
                }
            } else if !f.slot.contains('.') {
                p.push(format!("{what}: slot {:?} is neither the shell's nor a plugin's (<plugin>.<name>)", f.slot));
            }
        }
    }

    /// Its checks, docs, datasets and reports.
    fn declared_problems<'a>(&'a self, p: &mut Vec<String>, seen: &mut Seen<'a>) {
        for c in &self.checks {
            check_id(p, seen, "check", &c.id);
        }
        for d in &self.docs {
            let what = format!("doc {:?}", d.id);
            check_id(p, seen, "doc", &d.id);
            check_doc_path(p, &what, &d.path);
            check_needs(p, &what, d.needs.as_deref());
        }
        for ds in &self.datasets {
            let what = format!("dataset {:?}", ds.id);
            check_id(p, seen, "dataset", &ds.id);
            check_needs(p, &what, ds.needs.as_deref());
        }
        for r in &self.reports {
            let what = format!("report {:?}", r.id);
            check_id(p, seen, "report", &r.id);
            check_needs(p, &what, r.needs.as_deref());
        }
    }

    /// Its viewers, each declared once, checked (if at all) by a check it
    /// declares.
    fn viewer_problems<'a>(&'a self, p: &mut Vec<String>, seen: &mut Seen<'a>) {
        for v in &self.viewers {
            if let Some(check) = &v.check
                && !self.checks.iter().any(|c| &c.id == check)
            {
                p.push(format!("viewer {:?}: check {check:?} isn't one it declares", v.id));
            }
            if v.threads && !matches!(v.open, ViewerOpen::Component { .. }) {
                p.push(format!("viewer {:?}: only one that opens as a component has threads", v.id));
            }
            for (of, fit) in &v.fits {
                if !v.accepts.contains(of) {
                    p.push(format!("viewer {:?}: fits names {of:?}, which it doesn't accept", v.id));
                }
                if fit.is == Fit::Partly && fit.why.trim().is_empty() {
                    p.push(format!("viewer {:?}: {of:?} fits partly, and it doesn't say why", v.id));
                }
            }
            check_id(p, seen, "viewer", &v.id);
        }
    }

    /// Its offers: well named, well tagged, and none offered twice.
    fn offer_problems(&self, p: &mut Vec<String>) {
        for offer in &self.offers {
            offer_naming_problems(p, offer);
            if offer.capability == crate::service::DISCOVER_PERSONAL && !offer.personal {
                p.push(format!(
                    "offered capability {:?} is one account's, and isn't offered as personal",
                    offer.capability
                ));
            }
        }
        // One offer per capability and media type: another would only
        // compete with it.
        for (i, a) in self.offers.iter().enumerate() {
            for b in self.offers[i + 1..].iter().filter(|b| b.capability == a.capability) {
                for t in shared_media_types(a, b) {
                    p.push(format!("offered capability {:?} is offered twice for {t:?}", a.capability));
                }
            }
        }
    }

    /// Its prompts.
    fn prompt_problems<'a>(&'a self, p: &mut Vec<String>, seen: &mut Seen<'a>) {
        for pr in &self.prompts {
            let what = format!("prompt {:?}", pr.id);
            check_id(p, seen, "prompt", &pr.id);
            if pr.label.trim().is_empty() || pr.prompt.trim().is_empty() {
                p.push(format!("{what}: label and prompt must not be empty"));
            }
            check_needs(p, &what, pr.needs.as_deref());
        }
    }

    /// The capabilities it needs and the events it subscribes to.
    fn need_problems(&self, p: &mut Vec<String>) {
        let mut seen_needs = std::collections::HashSet::new();
        for need in &self.needs {
            if !is_capability_name(&need.capability) {
                p.push(format!(
                    "needed capability {:?}: must start with a lower-case letter and contain only lower-case letters, digits, '.', '-' or '_'",
                    need.capability
                ));
            }
            approval_named(p, "needed", &need.capability);
            if !seen_needs.insert(need.capability.as_str()) {
                p.push(format!("needed capability {:?} is declared twice", need.capability));
            }
        }
        for sub in &self.subscriptions {
            if !is_event_pattern(sub) {
                p.push(format!("subscription {:?}: must be '*', '<prefix>.*', or a valid event kind", sub));
            }
        }
    }

    /// Its jobs: one schedule each, and a timeout within bounds.
    fn job_problems<'a>(&'a self, p: &mut Vec<String>, seen: &mut Seen<'a>) {
        for job in &self.jobs {
            let what = format!("job {:?}", job.id);
            check_id(p, seen, "job", &job.id);
            match (job.interval_secs, job.cron.as_deref()) {
                (Some(_), Some(_)) => p.push(format!("{what}: declare either interval_secs or cron, not both")),
                (None, None) => p.push(format!("{what}: must declare either interval_secs or cron")),
                (Some(secs), None) => {
                    if secs < 10 {
                        p.push(format!("{what}: interval_secs ({secs}) must be at least 10"));
                    }
                }
                (None, Some(expr)) => {
                    if let Err(err) = cron::CronSchedule::parse(expr) {
                        p.push(format!("{what}: invalid cron {expr:?}: {err}"));
                    }
                }
            }
            if let Some(t) = job.timeout_secs
                && (t == 0 || t > 3600)
            {
                p.push(format!("{what}: timeout_secs ({t}) must be between 1 and 3600"));
            }
        }
    }

    /// Its frontends and what they reference.
    fn frontend_problems<'a>(&'a self, p: &mut Vec<String>, seen: &mut Seen<'a>) {
        for f in &self.frontends {
            let what = format!("frontend {:?}", f.id);
            check_id(p, seen, "frontend", &f.id);
            if f.name.trim().is_empty() {
                p.push(format!("{what}: name must not be empty"));
            }
            if !is_valid_frontend_slug(&f.default_slug) {
                p.push(format!(
                    "{what}: default_slug {:?} must be 1-48 lower-case letters, digits or hyphens and not reserved",
                    f.default_slug
                ));
            }
            for v in &f.views {
                if v.plugin.trim().is_empty() || v.view.trim().is_empty() {
                    p.push(format!("{what}: view reference must name both plugin and view"));
                }
            }
            if f.media_types.iter().any(|t| t.trim().is_empty()) {
                p.push(format!("{what}: a media type has no id"));
            }
            for w in &f.widgets {
                if w.plugin.trim().is_empty() || w.widget.trim().is_empty() {
                    p.push(format!("{what}: widget reference must name both plugin and widget"));
                }
                if w.w == 0 || w.w > 12 || w.h == 0 {
                    p.push(format!("{what}: widget {:?} has invalid size {}x{}", w.widget, w.w, w.h));
                }
            }
        }
    }
}

/// The ids a manifest has declared so far, by kind.
type Seen<'a> = std::collections::HashSet<(&'static str, &'a str)>;

/// A capability named like an approval would be approved as that one: an
/// admin approving it would approve acting for them, hearing events,
/// running a program, fetching files, or a viewer's threads.
fn approval_named(p: &mut Vec<String>, what: &str, capability: &str) {
    let approvals = [
        Manifest::ACTS_WITH_APPROVAL,
        Manifest::HEARS_APPROVAL,
        Manifest::RUNS_APPROVAL,
        Manifest::FETCHES_APPROVAL,
        Manifest::THREADS_APPROVAL,
    ];
    for prefix in approvals {
        if capability.starts_with(prefix) {
            p.push(format!("{what} capability {capability:?}: {prefix:?} names approvals, not capabilities"));
        }
    }
}

/// An offer's capability name and tags.
fn offer_naming_problems(p: &mut Vec<String>, offer: &OfferedCapability) {
    if !is_capability_name(&offer.capability) {
        p.push(format!(
            "offered capability {:?}: must start with a lower-case letter and contain only lower-case letters, digits, '.', '-' or '_'",
            offer.capability
        ));
    }
    approval_named(p, "offered", &offer.capability);
    for tag in offer.tags.iter().filter(|t| !is_token(t)) {
        p.push(format!("offered capability {:?}: tag {:?} is invalid", offer.capability, tag));
    }
}

/// The media types two offers are both for: an offer for no media type is
/// for every one.
fn shared_media_types<'a>(a: &'a OfferedCapability, b: &'a OfferedCapability) -> Vec<&'a str> {
    match (a.media_types.is_empty(), b.media_types.is_empty()) {
        (true, true) => vec!["every media type"],
        (true, false) => b.media_types.iter().map(String::as_str).collect(),
        (false, for_every) => {
            a.media_types.iter().filter(|t| for_every || b.media_types.contains(t)).map(String::as_str).collect()
        }
    }
}

/// Lower-case letters, digits, '-' and '_', and at least one.
fn is_token(s: &str) -> bool {
    !s.is_empty() && s.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '-' | '_'))
}

fn check_id<'a>(p: &mut Vec<String>, seen: &mut Seen<'a>, kind: &'static str, id: &'a str) {
    if !is_id(id) {
        p.push(format!("{kind} {id:?}: id must be lower-case letters, digits and hyphens"));
    }
    if !seen.insert((kind, id)) {
        p.push(format!("{kind} {id:?} is declared twice"));
    }
}

fn check_icon(p: &mut Vec<String>, what: &str, icon: Option<&str>) {
    if icon.is_some_and(|i| !i.starts_with("data:image/")) {
        p.push(format!("{what}: icon must be a data:image/ URL"));
    }
}

/// A permission's name: lower-case letters and underscores.
fn check_needs(p: &mut Vec<String>, what: &str, needs: Option<&str>) {
    if let Some(n) = needs
        && (n.is_empty() || !n.chars().all(|c| c.is_ascii_lowercase() || c == '_'))
    {
        p.push(format!("{what}: needs {n:?} isn't a permission's name"));
    }
}

fn is_relative_path(s: &str) -> bool {
    !s.is_empty()
        && !s.starts_with('/')
        && !s.contains("://")
        && !s.contains('\\')
        && !s.split('/').any(|part| part.is_empty() || part == "." || part == "..")
}

fn check_doc_path(p: &mut Vec<String>, what: &str, path: &str) {
    if !is_relative_path(path) || !path.ends_with(".md") {
        p.push(format!("{what}: path {path:?} must be a relative .md path under /v1/docs/"));
    }
}

fn check_stylesheet_path(p: &mut Vec<String>, what: &str, path: &str) {
    if !is_relative_path(path) || !path.ends_with(".css") {
        p.push(format!("{what}: stylesheet {path:?} must be a relative .css path under /v1/ui/"));
    }
}

fn check_ui(p: &mut Vec<String>, what: &str, ui: &Ui) {
    let m = &ui.module;
    if !is_relative_path(m) || !m.ends_with(".js") {
        p.push(format!("{what}: ui.module {m:?} must be a relative .js path under /v1/ui/"));
    }
    // A valid custom element name: a letter first, a hyphen somewhere, and
    // nothing upper-case (the HTML rule, narrowed to ASCII).
    let e = &ui.element;
    let valid = e.starts_with(|c: char| c.is_ascii_lowercase())
        && e.contains('-')
        && e.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '-' | '.' | '_'));
    if !valid {
        p.push(format!("{what}: ui.element {e:?} is not a custom element name (lower case, with a hyphen)"));
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        Doc, DocSection, Fill, MediaType, PluginCheck, Section, Slot, SuggestedPrompt, View, Viewer, ViewerFit,
        ViewerVerb,
    };

    use super::*;

    fn view(id: &str, module: &str, element: &str) -> View {
        View {
            id: id.into(),
            label: "L".into(),
            icon: None,
            section: Section::Main,
            order: 0,
            ui: Ui { module: module.into(), element: element.into() },
            needs: None,
            by_media_type: false,
            unlisted: false,
            search_results: false,
            plugins_page: false,
            reads: vec![],
        }
    }

    #[test]
    fn problems_cover_prompts_repeated_offers_and_the_contract_version() {
        let prompt = |id: &str, label: &str, text: &str| SuggestedPrompt {
            id: id.into(),
            label: label.into(),
            prompt: text.into(),
            media_type: None,
            needs: None,
        };
        let m = Manifest {
            id: "shelf".into(),
            api_version: "v0".into(),
            prompts: vec![
                prompt("like", "Like …", "A novel like "),
                prompt("like", "", " "),
                prompt("Bad Id", "B", "b"),
            ],
            offers: vec![
                OfferedCapability::new("queue").media_type("book"),
                OfferedCapability::new("queue").media_type("audiobook"),
                OfferedCapability::new("queue").media_type("book").tag("http"),
                OfferedCapability::new("history"),
                OfferedCapability::new("history").media_type("book"),
                OfferedCapability::new(crate::service::DISCOVER_PERSONAL),
            ],
            ..Default::default()
        };
        let p = m.problems();
        let has = |text: &str| p.iter().any(|x| x.contains(text));
        assert!(has("\"discover.personal\" is one account's, and isn't offered as personal"), "{p:?}");
        assert!(has("speaks contract \"v0\""), "{p:?}");
        assert!(has("prompt \"like\" is declared twice"), "{p:?}");
        assert!(has("prompt \"like\": label and prompt must not be empty"), "{p:?}");
        assert!(has("prompt \"Bad Id\": id must be"), "{p:?}");
        assert!(has("offered capability \"queue\" is offered twice for \"book\""), "{p:?}");
        assert!(has("offered capability \"history\" is offered twice for \"book\""), "{p:?}");
        assert!(!has("\"audiobook\""), "a different media type is another offer: {p:?}");
    }

    #[test]
    fn offers_are_well_named_well_tagged_and_not_repeated() {
        let offers =
            |offers: Vec<OfferedCapability>| Manifest { id: "shelf".into(), offers, ..Default::default() }.problems();
        assert_eq!(
            offers(vec![
                OfferedCapability::new("queue").media_type("book").tag("http").tag("v2_x"),
                OfferedCapability::new("queue").media_type("zine"),
                OfferedCapability::new("history"),
            ]),
            Vec::<String>::new()
        );
        assert_eq!(
            offers(vec![
                OfferedCapability::new("Queue").tag("").tag("Http").tag("ok-1"),
                OfferedCapability::new("acts-with.request"),
                OfferedCapability::new("hears.item.*"),
            ]),
            [
                "offered capability \"Queue\": must start with a lower-case letter and contain only lower-case letters, digits, '.', '-' or '_'",
                "offered capability \"Queue\": tag \"\" is invalid",
                "offered capability \"Queue\": tag \"Http\" is invalid",
                "offered capability \"acts-with.request\": \"acts-with.\" names approvals, not capabilities",
                "offered capability \"hears.item.*\": must start with a lower-case letter and contain only lower-case letters, digits, '.', '-' or '_'",
                "offered capability \"hears.item.*\": \"hears.\" names approvals, not capabilities",
            ]
        );
        // An offer for no media type is for every one, so it overlaps any other.
        assert_eq!(
            offers(vec![
                OfferedCapability::new("queue"),
                OfferedCapability::new("queue"),
                OfferedCapability::new("history").media_type("book").media_type("zine"),
                OfferedCapability::new("history"),
            ]),
            [
                "offered capability \"queue\" is offered twice for \"every media type\"",
                "offered capability \"history\" is offered twice for \"book\"",
                "offered capability \"history\" is offered twice for \"zine\"",
            ]
        );
    }

    #[test]
    fn a_good_manifest_has_no_problems() {
        let m = Manifest {
            id: "calendar".into(),
            name: "Calendar".into(),
            version: "1".into(),
            views: vec![view("calendar", "ui/calendar.js", "palantarr-calendar")],
            docs: vec![
                Doc::operating("Calendar", "How to browse upcoming releases."),
                Doc::administering("Calendar", "Release calendar setup and details."),
            ],
            slots: vec![Slot {
                id: "calendar.day-badge".into(),
                label: "Day badge".into(),
                accepts: vec![FillKind::Stat],
            }],
            fills: vec![
                Fill {
                    id: "this-week".into(),
                    slot: "home.widget".into(),
                    label: "This week".into(),
                    order: 10,
                    content: FillContent::List,
                    needs: None,
                    ..Default::default()
                },
                Fill {
                    id: "week-view".into(),
                    slot: "home.widget".into(),
                    label: "Week".into(),
                    order: 20,
                    content: FillContent::Component {
                        ui: Ui { module: "week.js".into(), element: "palantarr-week".into() },
                    },
                    needs: None,
                    ..Default::default()
                },
                // Another plugin's slot: that plugin says what it takes.
                Fill {
                    id: "badge".into(),
                    slot: "library.item-badge".into(),
                    label: "Badge".into(),
                    order: 0,
                    content: FillContent::Stat,
                    needs: None,
                    ..Default::default()
                },
            ],
            ..Default::default()
        };
        assert_eq!(m.problems(), Vec::<String>::new());
        assert_eq!(m.api_version, API_VERSION);
    }

    #[test]
    fn a_type_is_browsed_by_a_field_it_declares_to_filter_and_group_by() {
        let problems = |field: crate::Field| {
            let zine = MediaType::new("zine", "Zines").field(field).browsed_by("genre");
            Manifest { media_types: vec![zine], ..Manifest::new("zines", "Zines", "1") }.problems()
        };
        assert_eq!(problems(crate::Field::genre()), Vec::<String>::new());
        for field in [crate::Field::author(), crate::Field::genre().unfiltered(), crate::Field::genre().ungrouped()] {
            assert_eq!(
                problems(field),
                ["media type \"zine\": browse_by \"genre\" is none of its fields offered to filter and group by"]
            );
        }
    }

    #[test]
    fn problems_name_what_is_wrong() {
        let m = Manifest {
            id: "Bad Id".into(),
            media_types: vec![MediaType::new("a", "A").icon("https://x/i.svg"), MediaType::new("a", "A again")],
            views: vec![
                view("v", "/abs.js", "x-v"),
                view("v", "../up.js", "x-v"),
                view("w", "a//b.js", "nohyphen"),
                view("x", "https://evil/x.js", "Upper-Case"),
                view("y", "y.css", "x-y"),
            ],
            slots: vec![
                Slot { id: "other.thing".into(), label: "T".into(), accepts: vec![FillKind::Stat] },
                Slot { id: "Bad Id.empty".into(), label: "E".into(), accepts: vec![] },
            ],
            fills: vec![
                Fill {
                    id: "s".into(),
                    slot: "settings.section".into(),
                    label: "S".into(),
                    order: 0,
                    content: FillContent::Stat,
                    needs: None,
                    ..Default::default()
                },
                Fill {
                    id: "s".into(),
                    slot: "home.widget".into(),
                    label: "S".into(),
                    order: 0,
                    content: FillContent::Stat,
                    needs: None,
                    ..Default::default()
                },
                Fill {
                    id: "n".into(),
                    slot: "nowhere".into(),
                    label: "N".into(),
                    order: 0,
                    content: FillContent::List,
                    needs: None,
                    ..Default::default()
                },
            ],
            docs: vec![
                Doc {
                    id: "g".into(),
                    label: "G".into(),
                    path: "../up.md".into(),
                    section: DocSection::Administering,
                    blurb: None,
                    needs: None,
                },
                Doc {
                    id: "g".into(),
                    label: "G2".into(),
                    path: "guide.html".into(),
                    section: DocSection::Operating,
                    blurb: None,
                    needs: Some("NOPE".into()),
                },
            ],
            ..Default::default()
        };
        let p = m.problems().join("\n");
        for expected in [
            "plugin id \"Bad Id\"",
            "media type \"a\" is declared twice",
            "media type \"a\": icon must be a data:image/ URL",
            "view \"v\" is declared twice",
            "\"/abs.js\" must be a relative",
            "\"../up.js\" must be a relative",
            "\"a//b.js\" must be a relative",
            "\"nohyphen\" is not a custom element name",
            "\"https://evil/x.js\" must be a relative",
            "\"Upper-Case\" is not a custom element name",
            "slot \"other.thing\": must be Bad Id.<name>",
            "slot \"Bad Id.empty\": accepts no kind of fill",
            "fill \"s\": slot \"settings.section\" takes [Component], not Stat",
            "fill \"n\": slot \"nowhere\" is neither the shell's",
            "fill \"s\" is declared twice",
            "\"y.css\" must be a relative .js path",
            "doc \"g\" is declared twice",
            "\"../up.md\" must be a relative .md path",
            "\"guide.html\" must be a relative .md path",
            "needs \"NOPE\" isn't a permission's name",
        ] {
            assert!(p.contains(expected), "missing {expected:?} in:\n{p}");
        }
    }

    #[test]
    fn only_a_viewer_with_a_screen_of_its_plugins_has_threads() {
        let viewer =
            |id: &str, open| Viewer { threads: true, ..Viewer::new(id, "V", ViewerVerb::Launch, ["*/*"], open) };
        let component = ViewerOpen::Component { module: "v.js".into(), element: "x-v".into() };
        let viewers = vec![viewer("a", component), viewer("b", ViewerOpen::Link), viewer("c", ViewerOpen::Session)];
        let m = Manifest { id: "p".into(), viewers, ..Default::default() };
        let why = |id: &str| format!("viewer {id:?}: only one that opens as a component has threads");
        assert_eq!(m.problems(), [why("b"), why("c")]);
    }

    #[test]
    fn a_viewer_says_how_well_it_opens_only_what_it_accepts_and_why_not_well() {
        let fit = |is, why: &str| ViewerFit { is, why: why.into() };
        let fits = [
            ("a/b", fit(Fit::Partly, "no sound")),
            ("c/d", fit(Fit::Partly, " ")),
            ("e/f", fit(Fit::Well, "")),
            ("g/h", fit(Fit::Untried, "")),
        ];
        let fits = fits.into_iter().map(|(of, fit)| (of.to_owned(), fit)).collect();
        let viewer = Viewer { fits, ..Viewer::link("v", "V", ViewerVerb::Launch, ["a/b", "c/d", "g/h"]) };
        let m = Manifest { id: "p".into(), viewers: vec![viewer], ..Default::default() };
        assert_eq!(
            m.problems(),
            [
                "viewer \"v\": \"c/d\" fits partly, and it doesn't say why",
                "viewer \"v\": fits names \"e/f\", which it doesn't accept",
            ]
        );
    }

    #[test]
    fn how_well_a_newer_sdk_says_a_viewer_opens_one_reads_as_untried() {
        let fit: ViewerFit = serde_json::from_str(r#"{ "is": "sideways", "why": "?" }"#).unwrap();
        assert_eq!(fit, ViewerFit { is: Fit::Untried, why: "?".into() });
    }

    #[test]
    fn a_viewer_is_checked_by_a_check_its_plugin_declares() {
        let viewer = |id: &str, check: Option<&str>| Viewer {
            check: check.map(Into::into),
            ..Viewer::link(id, "V", ViewerVerb::Launch, ["*/*"])
        };
        let m = Manifest {
            id: "p".into(),
            checks: vec![PluginCheck { id: "installed".into(), label: "Installed".into() }],
            viewers: vec![
                viewer("a", Some("installed")),
                viewer("b", Some("missing")),
                viewer("c", None),
                viewer("a", None),
            ],
            ..Default::default()
        };
        assert_eq!(
            m.problems(),
            vec![
                "viewer \"b\": check \"missing\" isn't one it declares".to_string(),
                "viewer \"a\" is declared twice".to_string(),
            ]
        );
    }

    #[test]
    fn an_item_fill_is_for_the_media_types_it_names_or_its_plugins() {
        let panel = |id: &str| Fill {
            id: id.into(),
            slot: "item.panel".into(),
            content: FillContent::List,
            ..Default::default()
        };
        // A plugin of no media type: each item fill names its own, or any.
        let m = Manifest {
            id: "subs".into(),
            fills: vec![
                panel("unnamed"),
                panel("named").for_media_types(&["film", "show"]),
                panel("any").for_media_types(&[crate::ANY_MEDIA_TYPE]),
                Fill { id: "home".into(), slot: "home.widget".into(), ..Default::default() }.for_media_types(&["film"]),
            ],
            ..Default::default()
        };
        assert_eq!(
            m.problems(),
            [
                "fill \"unnamed\": slot \"item.panel\" is shown for an item: name the media types it's for, or \"*\" for any",
                "fill \"home\": media types scope an item.* fill only, not slot \"home.widget\"",
            ]
        );
        // A plugin's own media types are its item fills' unless they name others.
        let own = Manifest {
            id: "shelf".into(),
            media_types: vec![MediaType::new("zine", "Zines")],
            fills: vec![panel("unnamed"), panel("named").for_media_types(&["comic"])],
            ..Default::default()
        };
        assert_eq!(own.problems(), Vec::<String>::new());
        assert_eq!(own.fills[0].media_types_for(&own.media_types), ["zine"]);
        assert_eq!(own.fills[1].media_types_for(&own.media_types), ["comic"]);
        assert!(m.fills[3].media_types_for(&own.media_types).is_empty(), "not an item fill");
    }

    #[test]
    fn stylesheet_fill_and_branding_types_validate_and_round_trip() {
        let good = Manifest {
            id: "nord-theme".into(),
            name: "Nord Theme".into(),
            version: "1.0.0".into(),
            fills: vec![Fill {
                id: "nord".into(),
                slot: "shell.theme".into(),
                label: "Nord".into(),
                content: FillContent::Stylesheet { stylesheet: "nord.css".into() },
                ..Default::default()
            }],
            ..Default::default()
        };
        assert_eq!(good.problems(), Vec::<String>::new());

        let bad = Manifest {
            id: "bad-theme".into(),
            name: "Bad".into(),
            version: "1.0.0".into(),
            fills: vec![
                Fill {
                    id: "bad-path".into(),
                    slot: "shell.theme".into(),
                    label: "Bad".into(),
                    content: FillContent::Stylesheet { stylesheet: "../evil.css".into() },
                    ..Default::default()
                },
                Fill {
                    id: "wrong-ext".into(),
                    slot: "shell.theme".into(),
                    label: "Wrong ext".into(),
                    content: FillContent::Stylesheet { stylesheet: "theme.js".into() },
                    ..Default::default()
                },
                Fill {
                    id: "wrong-slot".into(),
                    slot: "home.widget".into(),
                    label: "Wrong slot".into(),
                    content: FillContent::Stylesheet { stylesheet: "theme.css".into() },
                    ..Default::default()
                },
            ],
            ..Default::default()
        };
        let p = bad.problems().join("\n");
        assert!(p.contains("must be a relative .css path"), "{p}");
        assert!(p.contains("takes [Stat, Stats, List, Component], not Stylesheet"), "{p}");
    }
}
