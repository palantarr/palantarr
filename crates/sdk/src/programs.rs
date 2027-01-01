//! Outside programs a plugin needs ([`Manifest::programs`]), and the
//! launcher that runs them where the server is the user's own machine:
//! `POST /api/v1/launches` on the plugin port, with the values for a
//! template's slots ([`LaunchRequest`]), then `GET /api/v1/launches/{id}`
//! for how it's going ([`Launch`]).
//!
//! A program runs only once an admin approves it, giving its path on that
//! machine, and only as one of its declared templates: each argument a
//! literal, a value the server checked against its slot's kind, another
//! approved program's path, or the launch's proxy. No shell, and no value
//! is ever an option. Every request a launched program makes through the
//! standard proxy environment, or its proxy part, is held to public
//! addresses (`outbound::Egress`).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::{Manifest, SettingKind, is_id};

/// The longest an [`SlotKind::Id`] value may be.
pub const ID_MAX: usize = 128;

/// A program outside palantarr a plugin needs (see [`Manifest::programs`]).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct Program {
    /// The plugin's own name for it, e.g. `fetcher`: lower-case letters,
    /// digits and hyphens. Approved as `runs.<name>`.
    pub name: String,
    /// What it's for, as the admin approving it reads it.
    pub purpose: String,
    /// How the plugin runs it, each an argument list. None: only its other
    /// programs run it, given its path ([`ArgPart::Program`]).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub runs: Vec<ArgTemplate>,
    /// Where it's got, by platform.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub get: Vec<ProgramSource>,
    /// On Android, the app it is: a launcher there starts it by intent,
    /// never runs a file. None: it isn't launched on Android.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub android: Option<AndroidApp>,
}

impl Program {
    pub fn new(name: impl Into<String>, purpose: impl Into<String>) -> Self {
        Program { name: name.into(), purpose: purpose.into(), ..Default::default() }
    }

    /// Run as `template` too.
    pub fn runs(mut self, template: ArgTemplate) -> Self {
        self.runs.push(template);
        self
    }

    /// Got from `source` too.
    pub fn got(mut self, source: ProgramSource) -> Self {
        self.get.push(source);
        self
    }

    /// On Android, `app`.
    pub fn on_android(self, app: AndroidApp) -> Self {
        Program { android: Some(app), ..self }
    }

    /// Its template `id`.
    pub fn template(&self, id: &str) -> Option<&ArgTemplate> {
        self.runs.iter().find(|t| t.id == id)
    }

    /// Where it's got for `os` on `arch` ([`ProgramSource`]'s names), if
    /// it's got there.
    pub fn source_for(&self, os: &str, arch: &str) -> Option<&ProgramSource> {
        self.get.iter().find(|s| s.os == os && s.arch == arch)
    }
}

/// One way a plugin runs a [`Program`]: its arguments, in order.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct ArgTemplate {
    /// Unique within the program: what a launch names.
    pub id: String,
    pub args: Vec<ArgPart>,
}

impl ArgTemplate {
    pub fn new(id: impl Into<String>, args: impl IntoIterator<Item = ArgPart>) -> Self {
        ArgTemplate { id: id.into(), args: args.into_iter().collect() }
    }

    /// Its slots, in order.
    pub fn slots(&self) -> impl Iterator<Item = (&str, &SlotKind)> + Clone {
        self.args.iter().filter_map(ArgPart::as_slot)
    }

    /// Its arguments for `values`, by slot name. A value is refused if it
    /// could be an option or end its argument ([`refused_value`]), or if
    /// `check(takes, value)` says why (the launcher's: [`SlotKind::refuses`]
    /// and where a path leads). Another program's part is the path
    /// `program` gives for it, left out where it gives none (a plugin that
    /// runs it natively finds it by name); the proxy part is `proxy`, left
    /// out without one.
    pub fn render(
        &self,
        values: &BTreeMap<String, String>,
        mut check: impl FnMut(&SlotKind, &str) -> Option<String>,
        mut program: impl FnMut(&str) -> Option<String>,
        proxy: Option<&str>,
    ) -> Result<Vec<String>, String> {
        no_other_slot(&self.id, values, &self.slots())?;
        let mut args = vec![];
        for part in &self.args {
            args.extend(part.filled(&self.id, values, &mut check, &mut program, proxy)?);
        }
        Ok(args)
    }
}

/// Refuses `values` naming a slot that isn't one of `slots`: a value only
/// ever fills a slot its template declares.
fn no_other_slot<'a>(
    id: &str,
    values: &BTreeMap<String, String>,
    slots: &(impl Iterator<Item = (&'a str, &'a SlotKind)> + Clone),
) -> Result<(), String> {
    match values.keys().find(|k| !slots.clone().any(|(name, _)| name == k.as_str())) {
        Some(extra) => Err(format!("{id} has no slot {extra:?}")),
        None => Ok(()),
    }
}

/// One argument of an [`ArgTemplate`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(tag = "part", rename_all = "snake_case")]
pub enum ArgPart {
    /// Passed as it is: an option, or its fixed value.
    Literal { value: String },
    /// A value the plugin gives at launch, by `name`, checked against what
    /// it `takes`, after `prefix` (e.g. `--output=`) if one.
    Slot {
        name: String,
        takes: SlotKind,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        prefix: String,
    },
    /// Another of the plugin's programs' approved path, after `prefix`: the
    /// server fills it in.
    Program {
        program: String,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        prefix: String,
    },
    /// The launch's proxy (`http://127.0.0.1:<port>`), after `prefix` (e.g.
    /// `--proxy=`): the server fills it in, for a program that takes its
    /// proxy as an argument as well as from the environment.
    Proxy {
        #[serde(default, skip_serializing_if = "String::is_empty")]
        prefix: String,
    },
    /// A part from a newer contract: a template with one isn't launched.
    #[serde(other)]
    Unknown,
}

impl ArgPart {
    pub fn literal(value: impl Into<String>) -> Self {
        ArgPart::Literal { value: value.into() }
    }

    pub fn slot(name: impl Into<String>, takes: SlotKind) -> Self {
        ArgPart::Slot { name: name.into(), takes, prefix: String::new() }
    }

    pub fn program(program: impl Into<String>) -> Self {
        ArgPart::Program { program: program.into(), prefix: String::new() }
    }

    pub fn proxy() -> Self {
        ArgPart::Proxy { prefix: String::new() }
    }

    /// The same, after `prefix` (a slot's, a program's or the proxy's).
    pub fn after(self, prefix: impl Into<String>) -> Self {
        match self {
            ArgPart::Slot { name, takes, .. } => ArgPart::Slot { name, takes, prefix: prefix.into() },
            ArgPart::Program { program, .. } => ArgPart::Program { program, prefix: prefix.into() },
            ArgPart::Proxy { .. } => ArgPart::Proxy { prefix: prefix.into() },
            other => other,
        }
    }

    /// Its slot, if it's one.
    fn as_slot(&self) -> Option<(&str, &SlotKind)> {
        match self {
            ArgPart::Slot { name, takes, .. } => Some((name.as_str(), takes)),
            _ => None,
        }
    }

    /// It, filled in for template `id` (see [`ArgTemplate::render`]): none
    /// where it's left out.
    fn filled(
        &self,
        id: &str,
        values: &BTreeMap<String, String>,
        check: &mut impl FnMut(&SlotKind, &str) -> Option<String>,
        program: &mut impl FnMut(&str) -> Option<String>,
        proxy: Option<&str>,
    ) -> Result<Option<String>, String> {
        Ok(match self {
            ArgPart::Literal { value } => Some(value.clone()),
            ArgPart::Slot { name, takes, prefix } => {
                let Some(value) = values.get(name) else {
                    return Err(format!("slot {name:?} needs a value"));
                };
                if let Some(why) = refused_value(value).map(str::to_owned).or_else(|| check(takes, value)) {
                    return Err(format!("slot {name:?}: {value:?} {why}"));
                }
                Some(format!("{prefix}{value}"))
            }
            ArgPart::Program { program: name, prefix } => program(name).map(|p| format!("{prefix}{p}")),
            ArgPart::Proxy { prefix } => proxy.map(|p| format!("{prefix}{p}")),
            ArgPart::Unknown => return Err(format!("{id} has a part from a newer contract")),
        })
    }
}

/// What a slot takes. Whatever the kind, a value is never empty, never
/// starts with `-` and holds no NUL or line break ([`refused_value`]).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum SlotKind {
    /// ASCII letters, digits, `.`, `_`, `:` and `-`, at most [`ID_MAX`].
    Id,
    /// An absolute path, with no `.` or `..` part, under the directory the
    /// plugin's [`SettingKind::Directory`] setting `under` holds as an
    /// admin set it (not its default). The server checks where it leads.
    Path { under: String },
    /// One of `values`, as declared: a core, a format.
    Choice { values: Vec<String> },
    /// An `http` or `https` URL, with no whitespace, whose host isn't
    /// `localhost` or an address of this machine or a private network
    /// (`outbound::check_public_url`); where a name leads is the launch's
    /// proxy's to judge.
    Url,
    /// A kind from a newer contract: never filled.
    #[serde(other)]
    Unknown,
}

impl SlotKind {
    /// One of `values`.
    pub fn choice(values: &[&str]) -> Self {
        SlotKind::Choice { values: values.iter().map(|v| (*v).to_owned()).collect() }
    }

    /// Why `value` isn't one of these, as far as it can be told without
    /// the machine (a path's directory is the server's to check), said of
    /// it ("isn't …"); none if it is.
    pub fn refuses(&self, value: &str) -> Option<String> {
        if let Some(why) = refused_value(value) {
            return Some(why.into());
        }
        let isnt = match self {
            SlotKind::Id => (value.len() > ID_MAX
                || !value.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | ':' | '-')))
            .then(|| format!("an id: letters, digits, '.', '_', ':' and '-', at most {ID_MAX}")),
            SlotKind::Path { .. } => {
                let up = value.split(['/', '\\']).any(|part| part == "." || part == "..");
                (!is_absolute(value) || up).then(|| "an absolute path, with no '.' or '..' part".into())
            }
            SlotKind::Choice { values } => {
                (!values.iter().any(|v| v == value)).then(|| format!("one of {}", values.join(", ")))
            }
            SlotKind::Url => {
                let why = if value.chars().any(char::is_whitespace) {
                    Err("it holds whitespace".to_owned())
                } else {
                    crate::outbound::check_public_url(value)
                };
                why.err().map(|why| format!("a public http or https URL: {why}"))
            }
            SlotKind::Unknown => Some("a kind of value this server knows".into()),
        };
        isnt.map(|what| format!("isn't {what}"))
    }
}

/// Absolute here or on Windows: `/x`, `C:\x`, `C:/x` or `\\server\share`.
fn is_absolute(path: &str) -> bool {
    let b = path.as_bytes();
    path.starts_with('/')
        || path.starts_with("\\\\")
        || (b.len() >= 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && matches!(b[2], b'\\' | b'/'))
}

/// Why `value` can't be an argument whatever it's for, said of it: it would
/// be read as an option, or end the argument early; none if it can.
pub fn refused_value(value: &str) -> Option<&'static str> {
    if value.is_empty() {
        Some("is empty")
    } else if value.starts_with('-') {
        Some("starts with '-', so it would be read as an option")
    } else if value.contains(['\0', '\n', '\r']) {
        Some("holds a NUL or a line break")
    } else {
        None
    }
}

/// Where a [`Program`] is got for one platform: the program's own file, or
/// an archive holding it ([`ProgramSource::member`]). Where an admin
/// approves the program without a path, a launcher's server may fetch it,
/// check it and keep it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct ProgramSource {
    /// `windows`, `linux` or `macos`.
    pub os: String,
    /// `x86_64` or `aarch64`.
    pub arch: String,
    /// An `https` URL of the file.
    pub url: String,
    /// Its SHA-256, lower-case hex.
    pub sha256: String,
    /// Its size in bytes, as the admin approving it is shown: a fetch of
    /// any other size is refused.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<u64>,
    /// Where the file is an archive of the program (a `.zip`, `.tar.xz` or
    /// `.tar.gz`, as its URL names it): the program's path inside it,
    /// `/`-separated, e.g. `tool-1.2/bin/tool`. Only that is unpacked and
    /// kept; `sha256` and `size` are the archive's. None: the file is the
    /// program.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub member: Option<String>,
}

impl ProgramSource {
    /// The archive it is, where it names a [`member`](Self::member): by its
    /// URL's file name. None for the program's own file, or an archive of
    /// a kind not read.
    pub fn archive(&self) -> Option<ArchiveKind> {
        self.member.as_ref()?;
        let name = self.url.split(['?', '#']).next().unwrap_or_default().to_ascii_lowercase();
        if name.ends_with(".zip") {
            Some(ArchiveKind::Zip)
        } else if name.ends_with(".tar.xz") {
            Some(ArchiveKind::TarXz)
        } else if name.ends_with(".tar.gz") || name.ends_with(".tgz") {
            Some(ArchiveKind::TarGz)
        } else {
            None
        }
    }
}

/// The archives a [`ProgramSource::member`] is unpacked from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ArchiveKind {
    Zip,
    TarXz,
    TarGz,
}

/// Whether `member` is a plain path inside an archive: `/`-separated
/// names, none empty, `.` or `..`, no `\` or drive, not absolute.
pub fn is_member_path(member: &str) -> bool {
    !member.is_empty()
        && !member.contains(['\\', ':', '\0'])
        && member.split('/').all(|name| !matches!(name, "" | "." | ".."))
}

// --- On Android ---

/// The action an [`IntentTemplate`] with none starts its app with.
pub const MAIN_ACTION: &str = "android.intent.action.MAIN";

/// A [`Program`] on Android: an app, started by intent. An admin approves it
/// as installed, pinning its package and its signing certificate.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct AndroidApp {
    /// Its package name, e.g. `org.example.player`.
    pub package: String,
    /// How the plugin starts it, each an intent: a launch names one by its
    /// id, as it names an [`ArgTemplate`] elsewhere.
    pub intents: Vec<IntentTemplate>,
}

impl AndroidApp {
    pub fn new(package: impl Into<String>) -> Self {
        AndroidApp { package: package.into(), intents: vec![] }
    }

    /// Started as `intent` too.
    pub fn starts(mut self, intent: IntentTemplate) -> Self {
        self.intents.push(intent);
        self
    }

    /// Its intent `id`.
    pub fn intent(&self, id: &str) -> Option<&IntentTemplate> {
        self.intents.iter().find(|t| t.id == id)
    }
}

/// One way a plugin starts an [`AndroidApp`]: an explicit intent to its
/// package. Its action, activity, MIME type and extras' keys are the
/// plugin's declaration; a launch's values fill only its slots, in the data
/// URI and the extras' values, checked as an [`ArgTemplate`]'s are.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct IntentTemplate {
    /// Unique within the app: what a launch names.
    pub id: String,
    /// e.g. `android.intent.action.VIEW`; none: [`MAIN_ACTION`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub action: Option<String>,
    /// The activity's whole class name; none: the package's activity for
    /// the action and data, as the system finds it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub activity: Option<String>,
    /// Its data URI: a literal, or a slot after its scheme (`prefix`, e.g.
    /// `package:`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data: Option<ArgPart>,
    /// The data's MIME type, e.g. `video/*`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mime: Option<String>,
    /// Its string extras.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub extras: Vec<IntentExtra>,
}

/// A string extra of an [`IntentTemplate`]: its key is declared, its value
/// a literal or a slot.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct IntentExtra {
    pub key: String,
    pub value: ArgPart,
}

impl IntentExtra {
    pub fn new(key: impl Into<String>, value: ArgPart) -> Self {
        IntentExtra { key: key.into(), value }
    }
}

impl IntentTemplate {
    pub fn new(id: impl Into<String>) -> Self {
        IntentTemplate { id: id.into(), ..Default::default() }
    }

    /// With `action`.
    pub fn action(self, action: impl Into<String>) -> Self {
        IntentTemplate { action: Some(action.into()), ..self }
    }

    /// To `activity`.
    pub fn activity(self, activity: impl Into<String>) -> Self {
        IntentTemplate { activity: Some(activity.into()), ..self }
    }

    /// With `data` as its URI.
    pub fn data(self, data: ArgPart) -> Self {
        IntentTemplate { data: Some(data), ..self }
    }

    /// With extra `key` too.
    pub fn extra(mut self, key: impl Into<String>, value: ArgPart) -> Self {
        self.extras.push(IntentExtra::new(key, value));
        self
    }

    /// Its parts: its data, then its extras' values.
    fn parts(&self) -> impl Iterator<Item = &ArgPart> + Clone {
        self.data.iter().chain(self.extras.iter().map(|e| &e.value))
    }

    /// Its slots, in order.
    pub fn slots(&self) -> impl Iterator<Item = (&str, &SlotKind)> + Clone {
        self.parts().filter_map(ArgPart::as_slot)
    }

    /// The intent to `package` for `values`, by slot name, each checked as
    /// [`ArgTemplate::render`] checks one. Its keys are only ever its own.
    pub fn render(
        &self,
        package: &str,
        values: &BTreeMap<String, String>,
        mut check: impl FnMut(&SlotKind, &str) -> Option<String>,
    ) -> Result<Intent, String> {
        no_other_slot(&self.id, values, &self.slots())?;
        let mut fill = |part: &ArgPart| part.filled(&self.id, values, &mut check, &mut |_| None, None);
        let data = self.data.as_ref().map(&mut fill).transpose()?.flatten();
        let mut extras = BTreeMap::new();
        for extra in &self.extras {
            extras.extend(fill(&extra.value)?.map(|v| (extra.key.clone(), v)));
        }
        Ok(Intent {
            package: package.to_owned(),
            action: self.action.clone().unwrap_or_else(|| MAIN_ACTION.to_owned()),
            activity: self.activity.clone(),
            data,
            mime: self.mime.clone(),
            extras,
        })
    }
}

/// An intent, filled from an [`IntentTemplate`]: what a launcher on
/// Android starts.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Intent {
    pub package: String,
    pub action: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub activity: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mime: Option<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub extras: BTreeMap<String, String>,
}

/// Whether `name` is a Java-style dotted name: at least two parts, each a
/// letter then letters, digits, `_` (and `$`, for a class).
fn is_dotted(name: &str, class: bool) -> bool {
    let part = |p: &str| {
        let mut chars = p.chars();
        chars.next().is_some_and(|c| c.is_ascii_alphabetic())
            && chars.all(|c| c.is_ascii_alphanumeric() || c == '_' || (class && c == '$'))
    };
    name.split('.').count() >= 2 && name.split('.').all(part)
}

/// `POST /api/v1/launches` (plugin port): run one of the plugin's approved
/// programs as one of its templates.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct LaunchRequest {
    /// A [`Program::name`] of its own.
    pub program: String,
    /// An [`ArgTemplate::id`] of that program's.
    pub template: String,
    /// A value for each of the template's slots, by name.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub values: BTreeMap<String, String>,
}

impl LaunchRequest {
    pub fn new(program: impl Into<String>, template: impl Into<String>) -> Self {
        LaunchRequest { program: program.into(), template: template.into(), values: BTreeMap::new() }
    }

    /// With `value` for slot `name`.
    pub fn value(mut self, name: impl Into<String>, value: impl Into<String>) -> Self {
        self.values.insert(name.into(), value.into());
        self
    }
}

/// A launched program, as `GET /api/v1/launches/{id}` answers it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct Launch {
    pub id: String,
    pub program: String,
    pub template: String,
    pub state: LaunchState,
    /// Its exit code, once it exited with one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exit_code: Option<i32>,
    /// Why it failed, when it did.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// What it wrote, line by line, after the `after` asked for; the server
    /// keeps the last lines only.
    #[serde(default)]
    pub lines: Vec<OutputLine>,
    /// How many earlier lines the server no longer keeps.
    #[serde(default, skip_serializing_if = "crate::is_zero")]
    pub dropped: u64,
}

impl Launch {
    /// Whether it's still running.
    pub fn running(&self) -> bool {
        self.state == LaunchState::Running
    }
}

/// Where a [`Launch`] is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum LaunchState {
    #[default]
    Running,
    /// It ended by itself: see [`Launch::exit_code`].
    Exited,
    /// Stopped by `POST /api/v1/launches/{id}/stop`.
    Stopped,
    /// It couldn't be run, or waited on: see [`Launch::error`].
    Failed,
    /// A state from a newer contract.
    #[serde(other)]
    Unknown,
}

/// One line a launched program wrote.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct OutputLine {
    /// Its number, from 1: ask `?after=` the last one read for the rest.
    pub n: u64,
    /// Whether it went to standard error, not standard output.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub stderr: bool,
    /// The line, without its ending; cut short past the server's limit.
    pub text: String,
}

impl Manifest {
    /// The approval a plugin running its program `<name>` is asked as:
    /// `runs.<name>`.
    pub const RUNS_APPROVAL: &str = "runs.";

    /// Its program `name`.
    pub fn program(&self, name: &str) -> Option<&Program> {
        self.programs.iter().find(|p| p.name == name)
    }

    /// What's wrong with its programs.
    pub(crate) fn program_problems(&self, p: &mut Vec<String>) {
        let mut seen = std::collections::HashSet::new();
        for prog in &self.programs {
            let what = format!("program {:?}", prog.name);
            if !is_id(&prog.name) {
                p.push(format!("{what}: name must be lower-case letters, digits and hyphens"));
            }
            if !seen.insert(prog.name.as_str()) {
                p.push(format!("{what} is declared twice"));
            }
            if prog.purpose.trim().is_empty() {
                p.push(format!("{what}: say what it's for"));
            }
            let mut ids = std::collections::HashSet::new();
            for t in &prog.runs {
                if !is_id(&t.id) || !ids.insert(t.id.as_str()) {
                    p.push(format!("{what}: template {:?} needs an id of its own", t.id));
                }
                self.template_problems(p, &format!("{what} template {:?}", t.id), prog, t);
            }
            for s in &prog.get {
                source_problems(p, &what, s);
            }
            if let Some(app) = &prog.android {
                self.app_problems(p, &what, app);
            }
        }
    }

    fn template_problems(&self, p: &mut Vec<String>, what: &str, prog: &Program, t: &ArgTemplate) {
        let mut slots = std::collections::HashSet::new();
        for part in &t.args {
            self.part_problems(p, what, part, &mut slots);
            if let ArgPart::Program { program, .. } = part
                && (*program == prog.name || self.program(program).is_none())
            {
                p.push(format!("{what}: names program {program:?}, not another it declares"));
            }
        }
    }

    /// What's wrong with `part`, its slot's name not among `slots` (the
    /// template's so far).
    fn part_problems<'a>(
        &self,
        p: &mut Vec<String>,
        what: &str,
        part: &'a ArgPart,
        slots: &mut std::collections::HashSet<&'a str>,
    ) {
        let broken = |prefix: &str| prefix.contains(['\0', '\n', '\r']);
        match part {
            ArgPart::Literal { value } if value.is_empty() || broken(value) => {
                p.push(format!("{what}: literal {value:?} is empty or holds a NUL or line break"));
            }
            ArgPart::Slot { name, takes, prefix } => {
                if !is_id(name) || !slots.insert(name.as_str()) {
                    p.push(format!("{what}: slot {name:?} needs a name of its own"));
                }
                if broken(prefix) {
                    p.push(format!("{what}: slot {name:?}'s prefix holds a NUL or line break"));
                }
                self.slot_kind_problems(p, &format!("{what}: slot {name:?}"), takes);
            }
            ArgPart::Program { program, prefix } if broken(prefix) => {
                p.push(format!("{what}: program {program:?}'s prefix holds a NUL or line break"));
            }
            ArgPart::Proxy { prefix } if broken(prefix) => {
                p.push(format!("{what}: the proxy's prefix holds a NUL or line break"));
            }
            _ => {}
        }
    }

    /// What's wrong with a program's Android `app`.
    fn app_problems(&self, p: &mut Vec<String>, what: &str, app: &AndroidApp) {
        if !is_dotted(&app.package, false) {
            p.push(format!("{what}: package {:?} isn't a package name", app.package));
        }
        let mut ids = std::collections::HashSet::new();
        for t in &app.intents {
            let what = format!("{what} intent {:?}", t.id);
            if !is_id(&t.id) || !ids.insert(t.id.as_str()) {
                p.push(format!("{what} needs an id of its own"));
            }
            let named = [("action", &t.action, false), ("activity", &t.activity, true)];
            for (field, value, class) in named {
                if let Some(v) = value.as_deref().filter(|v| !is_dotted(v, class)) {
                    p.push(format!("{what}: {field} {v:?} isn't a dotted name"));
                }
            }
            if let Some(mime) = t.mime.as_deref().filter(|m| m.is_empty() || m.contains(char::is_whitespace)) {
                p.push(format!("{what}: MIME type {mime:?} is empty or holds whitespace"));
            }
            let mut keys = std::collections::HashSet::new();
            for key in t.extras.iter().map(|e| e.key.as_str()) {
                if key.is_empty() || key.contains(char::is_control) || !keys.insert(key) {
                    p.push(format!("{what}: extra {key:?} needs a key of its own"));
                }
            }
            let mut slots = std::collections::HashSet::new();
            for part in t.parts() {
                self.part_problems(p, &what, part, &mut slots);
                if matches!(part, ArgPart::Program { .. } | ArgPart::Proxy { .. }) {
                    p.push(format!("{what}: an intent takes literals and slots, not {part:?}"));
                }
            }
        }
    }

    fn slot_kind_problems(&self, p: &mut Vec<String>, what: &str, takes: &SlotKind) {
        match takes {
            SlotKind::Path { under } => {
                let dir = self.settings.iter().find(|s| &s.id == under && s.kind == SettingKind::Directory);
                if dir.is_none() {
                    p.push(format!("{what}: under {under:?} isn't a directory setting it declares"));
                }
            }
            SlotKind::Choice { values } => {
                if values.is_empty() {
                    p.push(format!("{what}: a choice of none"));
                }
                for v in values.iter().filter(|v| refused_value(v).is_some()) {
                    p.push(format!("{what}: choice {v:?} can't be an argument"));
                }
            }
            _ => {}
        }
    }
}

/// What's wrong with a download's address and digest.
pub(crate) fn pin_problems(p: &mut Vec<String>, what: &str, url: &str, sha256: &str) {
    if !url.starts_with("https://") || url.chars().any(char::is_whitespace) {
        p.push(format!("{what}: got from {url:?}, not an https URL"));
    }
    if sha256.len() != 64 || !sha256.chars().all(|c| c.is_ascii_digit() || ('a'..='f').contains(&c)) {
        p.push(format!("{what}: sha256 {sha256:?} isn't 64 lower-case hex digits"));
    }
}

fn source_problems(p: &mut Vec<String>, what: &str, s: &ProgramSource) {
    if !matches!(s.os.as_str(), "windows" | "linux" | "macos") || !matches!(s.arch.as_str(), "x86_64" | "aarch64") {
        p.push(format!("{what}: got for {}/{}, not windows, linux or macos on x86_64 or aarch64", s.os, s.arch));
    }
    pin_problems(p, what, &s.url, &s.sha256);
    if let Some(member) = &s.member {
        if !is_member_path(member) {
            p.push(format!("{what}: member {member:?} isn't a plain path inside its archive"));
        }
        if s.archive().is_none() {
            p.push(format!("{what}: names a member, but {} isn't a .zip, .tar.xz or .tar.gz", s.url));
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::Setting;

    fn tool() -> Program {
        Program::new("tool", "Fetches things").runs(ArgTemplate::new(
            "fetch",
            [
                ArgPart::literal("--quiet"),
                ArgPart::slot("format", SlotKind::choice(&["best", "small"])),
                ArgPart::slot("out", SlotKind::Path { under: "dir".into() }).after("--out="),
                ArgPart::program("helper").after("--helper="),
                ArgPart::proxy().after("--proxy="),
                ArgPart::literal("--"),
                ArgPart::slot("url", SlotKind::Url),
            ],
        ))
    }

    fn manifest(programs: Vec<Program>) -> Manifest {
        Manifest {
            id: "fetcher".into(),
            settings: vec![Setting::new("dir", "Folder", SettingKind::Directory)],
            programs,
            ..Default::default()
        }
    }

    #[test]
    fn a_manifests_programs_read_and_write_and_an_old_one_has_none() {
        let m = manifest(vec![tool(), Program::new("helper", "Run by tool")]);
        assert_eq!(m.problems(), Vec::<String>::new());
        let v = serde_json::to_value(&m).unwrap();
        assert_eq!(
            v["programs"][0]["runs"][0]["args"][2],
            json!({"part": "slot", "name": "out",
            "takes": {"type": "path", "under": "dir"}, "prefix": "--out="})
        );
        assert_eq!(v["programs"][0]["runs"][0]["args"][4], json!({"part": "proxy", "prefix": "--proxy="}));
        assert_eq!(v["programs"][1], json!({"name": "helper", "purpose": "Run by tool"}));
        assert_eq!(serde_json::from_value::<Manifest>(v).unwrap(), m);
        let old: Manifest = serde_json::from_value(json!({"id": "x", "name": "X", "version": "1",
            "api_version": "v1", "media_types": []}))
        .unwrap();
        assert!(old.programs.is_empty());
        assert!(serde_json::to_value(&old).unwrap().get("programs").is_none());
    }

    #[test]
    fn a_part_or_kind_from_a_newer_contract_still_reads() {
        let t: ArgTemplate = serde_json::from_value(json!({"id": "t", "args": [
            {"part": "glob", "pattern": "*"}, {"part": "slot", "name": "s", "takes": {"type": "ipv6"}}]}))
        .unwrap();
        assert_eq!(t.args[0], ArgPart::Unknown);
        assert_eq!(t.slots().next(), Some(("s", &SlotKind::Unknown)));
        assert!(SlotKind::Unknown.refuses("x").is_some());
    }

    #[test]
    fn no_value_becomes_an_option_or_another_argument() {
        for kind in [SlotKind::Id, SlotKind::Url, SlotKind::choice(&["-x"]), SlotKind::Path { under: "dir".into() }] {
            for bad in ["", "-o", "--exec=calc", "a\nb", "a\rb", "a\0b"] {
                assert!(kind.refuses(bad).is_some(), "{kind:?} took {bad:?}");
            }
        }
        assert_eq!(refused_value("--exec"), Some("starts with '-', so it would be read as an option"));
        assert_eq!(refused_value(""), Some("is empty"));
    }

    #[test]
    fn each_kind_takes_its_own_values() {
        assert_eq!(SlotKind::Id.refuses("aqz-KE_bpKQ.1:2"), None);
        assert!(SlotKind::Id.refuses("a b").is_some() && SlotKind::Id.refuses(&"a".repeat(ID_MAX + 1)).is_some());
        assert!(SlotKind::Id.refuses("a/b").is_some());
        let path = SlotKind::Path { under: "dir".into() };
        for ok in ["/media/films/a.mkv", "C:\\media\\a.mkv", "D:/media/a %(title)s.mkv", "\\\\nas\\share\\a"] {
            assert_eq!(path.refuses(ok), None, "{ok}");
        }
        for bad in ["media/a", "/media/../etc/passwd", "C:\\media\\..\\x", "C:media", "./a"] {
            assert!(path.refuses(bad).is_some(), "{bad}");
        }
        assert_eq!(SlotKind::choice(&["best", "small"]).refuses("small"), None);
        assert_eq!(SlotKind::choice(&["best", "small"]).refuses("huge"), Some("isn't one of best, small".into()));
        assert_eq!(SlotKind::Url.refuses("https://video.example/watch?v=1"), None);
        assert_eq!(SlotKind::Url.refuses("https://93.184.216.34/v"), None);
        for bad in ["file:///etc/passwd", "https://", "https://a b", "https://a.example/b c", "video.example/v"] {
            assert!(SlotKind::Url.refuses(bad).is_some(), "{bad}");
        }
        for local in ["http://127.0.0.1:8080/v", "http://localhost/v", "http://[::1]/v", "http://10.0.0.5/v"] {
            let why = SlotKind::Url.refuses(local).unwrap_or_default();
            assert!(why.contains("this machine or a private network"), "{local}: {why}");
        }
    }

    #[test]
    fn a_template_renders_each_value_checked_and_each_program_given() {
        let t = &tool().runs[0];
        let values = |pairs: &[(&str, &str)]| -> BTreeMap<String, String> {
            pairs.iter().map(|(k, v)| ((*k).to_owned(), (*v).to_owned())).collect()
        };
        let good = values(&[("format", "best"), ("out", "/dl/a.mkv"), ("url", "https://v.example/1")]);
        let checked = |k: &SlotKind, v: &str| k.refuses(v);
        let helper = |p: &str| (p == "helper").then(|| "/opt/helper".into());
        let args = t.render(&good, checked, helper, Some("http://127.0.0.1:9")).unwrap();
        let want = ["--quiet", "best", "--out=/dl/a.mkv", "--helper=/opt/helper", "--proxy=http://127.0.0.1:9", "--"];
        assert_eq!(args, want.into_iter().chain(["https://v.example/1"]).collect::<Vec<_>>());
        // Natively: no check beyond never an option, a program found by
        // name, and no proxy part without one.
        let native = t.render(&values(&[("format", "any"), ("out", "dl"), ("url", "u")]), |_, _| None, |_| None, None);
        assert_eq!(native.unwrap(), ["--quiet", "any", "--out=dl", "--", "u"]);
        let refused = |given: &[(&str, &str)]| t.render(&values(given), checked, |_| None, None).unwrap_err();
        assert_eq!(refused(&[("format", "best")]), "slot \"out\" needs a value");
        let flag = refused(&[("format", "--exec=x"), ("out", "/a"), ("url", "https://v")]);
        assert_eq!(flag, "slot \"format\": \"--exec=x\" starts with '-', so it would be read as an option");
        let extra = refused(&[("format", "best"), ("out", "/a"), ("url", "https://v"), ("exec", "x")]);
        assert_eq!(extra, "fetch has no slot \"exec\"");
        let newer = ArgTemplate::new("t", [ArgPart::Unknown]).render(&BTreeMap::new(), checked, |_| None, None);
        assert_eq!(newer.unwrap_err(), "t has a part from a newer contract");
        // Never an option, even unchecked.
        let unchecked =
            t.render(&values(&[("format", "-x"), ("out", "/a"), ("url", "u")]), |_, _| None, |_| None, None);
        assert!(unchecked.is_err());
    }

    #[test]
    fn problems_name_what_is_wrong_with_a_program() {
        let bad = Program::new("Tool", " ")
            .runs(ArgTemplate::new(
                "t",
                [
                    ArgPart::literal(""),
                    ArgPart::slot("s", SlotKind::Path { under: "nowhere".into() }),
                    ArgPart::slot("s", SlotKind::choice(&[])),
                    ArgPart::slot("c", SlotKind::choice(&["-v"])),
                    ArgPart::program("missing"),
                    ArgPart::slot("p", SlotKind::Id).after("a\n"),
                    ArgPart::proxy().after("b\r"),
                ],
            ))
            .runs(ArgTemplate::new("t", []))
            .got(ProgramSource {
                os: "beos".into(),
                arch: "x86_64".into(),
                url: "http://x".into(),
                sha256: "AB".into(),
                ..Default::default()
            });
        let p = manifest(vec![bad.clone(), bad]).problems().join("\n");
        for expected in [
            "program \"Tool\": name must be",
            "program \"Tool\" is declared twice",
            "program \"Tool\": say what it's for",
            "template \"t\" needs an id of its own",
            "literal \"\" is empty",
            "slot \"s\": under \"nowhere\" isn't a directory setting",
            "slot \"s\" needs a name of its own",
            "slot \"s\": a choice of none",
            "slot \"c\": choice \"-v\" can't be an argument",
            "names program \"missing\", not another it declares",
            "slot \"p\"'s prefix holds",
            "the proxy's prefix holds",
            "got for beos/x86_64",
            "got from \"http://x\", not an https URL",
            "sha256 \"AB\" isn't 64",
        ] {
            assert!(p.contains(expected), "missing {expected:?} in:\n{p}");
        }
    }

    #[test]
    fn a_program_is_got_for_its_platform_with_its_size() {
        let got = |os: &str, arch: &str, size| ProgramSource {
            os: os.into(),
            arch: arch.into(),
            url: format!("https://tools.example/{os}-{arch}"),
            sha256: "a".repeat(64),
            size,
            member: None,
        };
        let p =
            Program::new("tool", "Fetches").got(got("linux", "x86_64", Some(41))).got(got("windows", "x86_64", None));
        assert_eq!(p.source_for("linux", "x86_64").map(|s| s.size), Some(Some(41)));
        assert_eq!(
            p.source_for("windows", "x86_64").map(|s| s.url.as_str()),
            Some("https://tools.example/windows-x86_64")
        );
        assert_eq!(p.source_for("macos", "aarch64"), None);
        let v = serde_json::to_value(&p.get[0]).unwrap();
        assert_eq!(v["size"], 41);
        assert!(serde_json::to_value(&p.get[1]).unwrap().get("size").is_none(), "a size is optional");
        assert_eq!(serde_json::from_value::<ProgramSource>(v).unwrap(), p.get[0]);
    }

    #[test]
    fn a_program_got_in_an_archive_names_its_member_and_none_is_its_own_file() {
        let own: ProgramSource = serde_json::from_value(json!({"os": "linux", "arch": "x86_64",
            "url": "https://tools.example/tool", "sha256": "a".repeat(64)}))
        .unwrap();
        assert_eq!((own.member.as_deref(), own.archive()), (None, None), "no member: the file itself");
        assert!(serde_json::to_value(&own).unwrap().get("member").is_none());
        let packed = ProgramSource {
            url: "https://tools.example/v2/tool-linux.tar.xz?dl=1".into(),
            member: Some("tool-2/bin/tool".into()),
            ..own.clone()
        };
        let v = serde_json::to_value(&packed).unwrap();
        assert_eq!(v["member"], "tool-2/bin/tool");
        assert_eq!(serde_json::from_value::<ProgramSource>(v).unwrap(), packed);
        let kind = |url: &str| ProgramSource { url: url.into(), member: Some("tool".into()), ..own.clone() }.archive();
        assert_eq!(kind("https://tools.example/tool.zip"), Some(ArchiveKind::Zip));
        assert_eq!(kind("https://tools.example/tool.TAR.XZ"), Some(ArchiveKind::TarXz));
        assert_eq!(kind("https://tools.example/tool.tar.gz#x"), Some(ArchiveKind::TarGz));
        assert_eq!(kind("https://tools.example/tool.tgz"), Some(ArchiveKind::TarGz));
        assert_eq!(kind("https://tools.example/tool.7z"), None);
    }

    #[test]
    fn an_archives_member_is_a_plain_path_inside_one_it_reads() {
        let source = |url: &str, member: &str| ProgramSource {
            os: "linux".into(),
            arch: "x86_64".into(),
            url: url.into(),
            sha256: "a".repeat(64),
            size: None,
            member: Some(member.into()),
        };
        let fine = Program::new("tool", "Fetches")
            .got(source("https://tools.example/tool.zip", "tool-1/bin/tool.exe"))
            .got(source("https://tools.example/tool.tar.xz", "tool"));
        assert_eq!(manifest(vec![fine]).problems(), Vec::<String>::new());
        let unplain = ["../tool", "a/../../tool", "/bin/tool", "a\\tool", "C:/tool", "a//tool", "a/./tool", "a/", ""];
        let bad = unplain
            .iter()
            .fold(Program::new("tool", "Fetches").got(source("https://tools.example/tool.7z", "tool")), |p, member| {
                p.got(source("https://tools.example/tool.zip", member))
            });
        let p = manifest(vec![bad]).problems().join("\n");
        assert!(p.contains("tool.7z isn't a .zip, .tar.xz or .tar.gz"), "{p}");
        for member in unplain {
            assert!(p.contains(&format!("member {member:?} isn't a plain path")), "{member}: {p}");
            assert!(!is_member_path(member), "{member}");
        }
        assert!(is_member_path("tool-1/bin/tool.exe"));
    }

    fn player() -> Program {
        let play = IntentTemplate::new("play")
            .action("android.intent.action.VIEW")
            .activity("org.example.player.PlayActivity")
            .data(ArgPart::slot("game", SlotKind::Url))
            .extra("CORE", ArgPart::slot("core", SlotKind::choice(&["snes", "gba"])))
            .extra("FULLSCREEN", ArgPart::literal("true"));
        let about = IntentTemplate::new("about").data(ArgPart::slot("app", SlotKind::Id).after("package:"));
        Program::new("player", "Plays games")
            .on_android(AndroidApp::new("org.example.player").starts(play).starts(about))
    }

    fn values(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
        pairs.iter().map(|(k, v)| ((*k).to_owned(), (*v).to_owned())).collect()
    }

    #[test]
    fn an_android_app_reads_and_writes_and_a_program_without_one_has_none() {
        let m = manifest(vec![player()]);
        assert_eq!(m.problems(), Vec::<String>::new());
        let v = serde_json::to_value(&m).unwrap();
        assert_eq!(v["programs"][0]["android"]["package"], "org.example.player");
        assert_eq!(
            v["programs"][0]["android"]["intents"][0]["extras"][1],
            json!({"key": "FULLSCREEN", "value": {"part": "literal", "value": "true"}})
        );
        assert_eq!(serde_json::from_value::<Manifest>(v).unwrap(), m);
        assert!(serde_json::to_value(tool()).unwrap().get("android").is_none());
    }

    #[test]
    fn an_intent_renders_each_value_checked_into_its_data_and_extras() {
        let app = player().android.unwrap();
        let checked = |k: &SlotKind, v: &str| k.refuses(v);
        let given = values(&[("game", "https://games.example/1"), ("core", "snes")]);
        let play = app.intent("play").unwrap().render(&app.package, &given, checked).unwrap();
        assert_eq!(
            play,
            Intent {
                package: "org.example.player".into(),
                action: "android.intent.action.VIEW".into(),
                activity: Some("org.example.player.PlayActivity".into()),
                data: Some("https://games.example/1".into()),
                mime: None,
                extras: values(&[("CORE", "snes"), ("FULLSCREEN", "true")]),
            }
        );
        let about = app.intent("about").unwrap().render(&app.package, &values(&[("app", "org.example.x")]), checked);
        assert_eq!(
            serde_json::to_value(about.unwrap()).unwrap(),
            json!({"package": "org.example.player", "action": MAIN_ACTION, "data": "package:org.example.x"})
        );
        let refused =
            app.intent("play").unwrap().render(&app.package, &values(&[("game", "https://g.example/1")]), checked);
        assert_eq!(refused.unwrap_err(), "slot \"core\" needs a value");
    }

    /// `a_launch_argument_cannot_become_a_flag` on Android: a value fills
    /// its own slot only, never an extra's key or an extra of its own.
    #[test]
    fn a_launch_value_cannot_become_an_extra() {
        let play = player().android.unwrap().intents.remove(0);
        let render = |given: &[(&str, &str)]| play.render("org.example.player", &values(given), |k, v| k.refuses(v));
        let own = render(&[("game", "https://g.example/1"), ("core", "snes"), ("EXEC", "x")]);
        assert_eq!(own.unwrap_err(), "play has no slot \"EXEC\"");
        for bad in ["-e", "--es=CORE", "snes\nEXEC", "a\0b", ""] {
            assert!(render(&[("game", "https://g.example/1"), ("core", bad)]).is_err(), "{bad:?}");
        }
        let odd = render(&[("game", "https://g.example/1?CORE=gba&FULLSCREEN=false"), ("core", "gba")]).unwrap();
        assert_eq!(odd.extras, values(&[("CORE", "gba"), ("FULLSCREEN", "true")]));
        assert_eq!(odd.data.as_deref(), Some("https://g.example/1?CORE=gba&FULLSCREEN=false"));
    }

    #[test]
    fn problems_name_what_is_wrong_with_an_android_app() {
        let bad = IntentTemplate::new("Play")
            .action("VIEW")
            .activity("org.example.Play Activity")
            .data(ArgPart::proxy())
            .extra("", ArgPart::literal("x"))
            .extra("K", ArgPart::slot("s", SlotKind::Id))
            .extra("K", ArgPart::slot("s", SlotKind::Path { under: "nowhere".into() }));
        let bad = IntentTemplate { mime: Some("video/ mp4".into()), ..bad };
        let app = AndroidApp::new("player").starts(bad.clone()).starts(bad);
        let p = manifest(vec![Program::new("player", "Plays").on_android(app)]).problems().join("\n");
        for expected in [
            "package \"player\" isn't a package name",
            "intent \"Play\" needs an id of its own",
            "action \"VIEW\" isn't a dotted name",
            "activity \"org.example.Play Activity\" isn't a dotted name",
            "MIME type \"video/ mp4\"",
            "extra \"\" needs a key of its own",
            "extra \"K\" needs a key of its own",
            "slot \"s\" needs a name of its own",
            "slot \"s\": under \"nowhere\" isn't a directory setting",
            "an intent takes literals and slots, not Proxy",
        ] {
            assert!(p.contains(expected), "missing {expected:?} in:\n{p}");
        }
        for fine in ["org.example.player", "com.example.a_b2", "org.example.Outer$Inner"] {
            assert!(is_dotted(fine, true), "{fine}");
        }
        for unfit in ["player", "org..x", ".org.x", "org.2x", "org.x$y"] {
            assert!(!is_dotted(unfit, false), "{unfit}");
        }
    }

    #[test]
    fn a_launch_request_and_its_answer_read_and_write() {
        let req = LaunchRequest::new("tool", "fetch").value("url", "https://v.example/1");
        let v = serde_json::to_value(&req).unwrap();
        assert_eq!(v, json!({"program": "tool", "template": "fetch", "values": {"url": "https://v.example/1"}}));
        assert_eq!(serde_json::from_value::<LaunchRequest>(v).unwrap(), req);
        let launch: Launch = serde_json::from_value(json!({"id": "1", "program": "tool", "template": "fetch",
            "state": "exited", "exit_code": 0, "lines": [{"n": 1, "text": "done"}, {"n": 2, "stderr": true, "text": "w"}]}))
        .unwrap();
        assert!(!launch.running() && launch.exit_code == Some(0) && launch.lines[1].stderr);
        let newer: Launch =
            serde_json::from_value(json!({"id": "1", "program": "p", "template": "t", "state": "paused"})).unwrap();
        assert_eq!(newer.state, LaunchState::Unknown);
    }
}
