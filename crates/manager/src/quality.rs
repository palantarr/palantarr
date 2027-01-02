//! What the quality plugin makes of a title's profile and releases.

use palantarr_sdk::{
    BrokerRequest, DispatchMode, FailureKind, NeededCapability, ReleaseScoreRequest, ReleaseScores, ReleaseToScore,
    Why,
    runtime::{HostError, PluginError},
    service,
};
use palantarr_titles::quality::ParsedQuality;
use serde_json::json;

use crate::{Graded, joined, served};

/// What the quality plugin makes of a title's profile and the quality on
/// hand: brokered `release.score`, each pair asked once.
#[derive(Clone, Debug)]
pub struct Judge {
    media_type: String,
    /// (named, fallback, have, the release on hand) → (profile, cutoff met).
    known: std::collections::HashMap<Asked, (String, bool)>,
}

impl Judge {
    pub fn new(media_type: &str) -> Self {
        Self { media_type: media_type.into(), known: Default::default() }
    }

    /// The profile `named` is (another manager's name, the nearest; none,
    /// the media type's default), and whether `have` meets its cutoff.
    pub async fn cutoff(&mut self, named: Option<&str>, have: Option<&str>) -> Result<(String, bool), PluginError> {
        self.cutoff_or(named, None, have).await
    }

    /// As [`Self::cutoff`], `fallback` the profile when `named` names none.
    pub async fn cutoff_or(
        &mut self,
        named: Option<&str>,
        fallback: Option<&str>,
        have: Option<&str>,
    ) -> Result<(String, bool), PluginError> {
        self.known_for(named, fallback, have, None).await
    }

    /// As [`Self::cutoff_or`], the release on hand named (`have_release`).
    pub(crate) async fn known_for(
        &mut self,
        named: Option<&str>,
        fallback: Option<&str>,
        have: Option<&str>,
        have_release: Option<&str>,
    ) -> Result<(String, bool), PluginError> {
        let owned = |s: Option<&str>| s.map(str::to_owned);
        let pair = (owned(named), owned(fallback), owned(have), owned(have_release));
        if let Some(known) = self.known.get(&pair) {
            return Ok(known.clone());
        }
        let got = self.ask(named, fallback, have, have_release, vec![]).await?;
        let known = (got.profile, got.cutoff_met);
        self.known.insert(pair, known.clone());
        Ok(known)
    }

    /// `title`, its file here: owned, or cutoff unmet when it's monitored
    /// and what it has is below its profile's cutoff, its profile as the
    /// quality plugin names it. Owned, if the quality plugin can't say.
    pub async fn settle<T: Graded>(&mut self, title: &mut T) -> Result<(), PluginError> {
        let kept = title.profile().unwrap_or_default().to_owned();
        title.graded(kept, title.stands(false));
        if !title.monitored() {
            return Ok(());
        }
        let on_hand = title.grabs().imported_name().map(str::to_owned);
        let (profile, met) = self.known_for(title.profile(), None, title.on_hand(), on_hand.as_deref()).await?;
        title.graded(profile, title.stands(!met));
        Ok(())
    }

    /// `releases` judged under the profile `named`, given `have` on hand,
    /// the release `have_release` when that's known.
    pub async fn score(
        &self,
        named: Option<&str>,
        have: Option<&str>,
        have_release: Option<&str>,
        releases: Vec<ReleaseToScore>,
    ) -> Result<ReleaseScores, PluginError> {
        self.ask(named, None, have, have_release, releases).await
    }

    async fn ask(
        &self,
        named: Option<&str>,
        fallback: Option<&str>,
        have: Option<&str>,
        have_release: Option<&str>,
        releases: Vec<ReleaseToScore>,
    ) -> Result<ReleaseScores, PluginError> {
        let asked = ReleaseScoreRequest {
            media_type: self.media_type.clone(),
            profile: named.map(str::to_owned),
            fallback: fallback.map(str::to_owned),
            have: have.map(str::to_owned),
            have_release: have_release.map(str::to_owned),
            releases,
        };
        let resp = served()?
            .call_capability(
                &BrokerRequest::new(service::RELEASE_SCORE).media_type(&self.media_type).payload(json!(asked)),
            )
            .await
            .map_err(|e| match e {
                HostError::PermissionDenied { .. } => PluginError::from(e),
                e => PluginError::Upstream(format!("asking {}: {e}", service::RELEASE_SCORE)),
            })?;
        let Some(answer) = resp.answers.into_iter().next() else {
            return Err(match resp.failures.is_empty() {
                true => PluginError::Failed {
                    error: format!("no plugin offers {}: install Palantarr Quality", service::RELEASE_SCORE),
                    why: Why::not_set_up(),
                },
                false => PluginError::Upstream(joined(&resp.failures)),
            });
        };
        serde_json::from_value(answer.payload).map_err(|e| {
            PluginError::Upstream(format!(
                "{} answered {} with something else: {e}",
                answer.plugin,
                service::RELEASE_SCORE
            ))
        })
    }
}

/// Whether `e` is that there's no one to judge: no quality plugin, or this
/// one not approved to ask it. A library works without, its files not
/// compared, until an admin says otherwise.
pub(crate) fn nobody_judges(e: &PluginError) -> bool {
    match e {
        PluginError::PermissionDenied { permission, .. } => permission == service::RELEASE_SCORE,
        PluginError::Failed { why, .. } => why.kind == FailureKind::NotSetUp,
        _ => false,
    }
}

type Asked = (Option<String>, Option<String>, Option<String>, Option<String>);

/// The quality of the file at `path`, `named` as its name reads: its
/// headers' video codec and picture size over the name's
/// ([`palantarr_titles::quality::ParsedQuality::seen`]); the name's alone
/// where they aren't read.
pub async fn file_quality(path: &std::path::Path, named: ParsedQuality) -> ParsedQuality {
    file_seen(path, named).await.quality
}

/// What a file's headers say of it, beside what its name does.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FileSeen {
    /// Its quality ([`file_quality`]).
    pub quality: ParsedQuality,
    /// Its subtitle tracks' languages ([`crate::subtitles::tracks`]); none
    /// where they aren't read.
    pub subtitles: Vec<String>,
}

/// The file at `path`, its headers read once: its quality, `named` as its
/// name reads ([`file_quality`]), and its subtitle tracks.
pub async fn file_seen(path: &std::path::Path, named: ParsedQuality) -> FileSeen {
    let Some(probe) = crate::probed(&path.to_string_lossy()).await else {
        return FileSeen { quality: named, subtitles: vec![] };
    };
    let video = probe.streams.iter().find(|s| s.kind == palantarr_probe::Kind::Video);
    let quality = named.seen(video.and_then(|v| v.codec.as_deref()), video.and_then(|v| v.width.zip(v.height)));
    FileSeen { quality, subtitles: crate::subtitles::tracks(&probe) }
}

/// What a manager asks of the quality plugin.
pub fn quality_need(media_type: &str) -> NeededCapability {
    NeededCapability::new(service::RELEASE_SCORE)
        .required()
        .mode(DispatchMode::One)
        .reason("Which release to fetch, and whether what's on hand is good enough")
        .media_type(media_type)
}
