//! Another plugin's images, passed on by a plugin as its own.
//!
//! A plugin that hands a browser what other plugins answered it (their
//! answers to a capability it needs, in its own app's answer) hands out
//! each image under its own `GET /v1/images/relay/...` ([`Relayed::image`]),
//! and streams it from the plugin that gave it, through the server
//! ([`image`]): a screen in a frame shows only its own plugin's images, and
//! reaches another's only this way, as far as the relaying plugin's
//! approved need of that capability goes. Nothing is kept; the source's
//! `Cache-Control` and `ETag` go on with the bytes.

use crate::{
    ImageSize, http, image_ref, parse_image_ref,
    plugin::{ImageResponse, PluginError},
};

/// The first segment of a relayed image's reference.
const RELAY: &str = "relay";
/// A relayed image's media type segment when it's for none.
const ANY_TYPE: &str = "-";

/// An image `plugin` gave in its answer to `capability` (for `media_type`,
/// where it was for one): its own `reference` (`GET /v1/images/{reference}`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Relayed {
    pub capability: String,
    pub media_type: Option<String>,
    pub plugin: String,
    pub reference: String,
}

impl Relayed {
    /// The image `plugin` gave as `reference`, answering `capability` (for `media_type`).
    pub fn new(capability: &str, media_type: Option<&str>, plugin: &str, reference: &str) -> Self {
        Relayed {
            capability: capability.to_owned(),
            media_type: media_type.filter(|t| !t.is_empty()).map(str::to_owned),
            plugin: plugin.to_owned(),
            reference: reference.trim_start_matches('/').to_owned(),
        }
    }

    /// `image` as `plugin` gave it answering `capability` (for
    /// `media_type`), as `relayer` hands it to a browser: a `plugin-image:`
    /// reference as one of `relayer`'s own images; anything else (a URL, a
    /// `data:` image) as it is.
    pub fn image(relayer: &str, capability: &str, media_type: Option<&str>, plugin: &str, image: &str) -> String {
        match parse_image_ref(image) {
            Some(reference) => http::image_path(relayer, &Self::new(capability, media_type, plugin, reference).path()),
            None => image.to_owned(),
        }
    }

    /// The same, as the relaying plugin's own answers name it: its own
    /// `plugin-image:` reference.
    pub fn image_ref(capability: &str, media_type: Option<&str>, plugin: &str, image: &str) -> String {
        match parse_image_ref(image) {
            Some(reference) => image_ref(Self::new(capability, media_type, plugin, reference).path()),
            None => image.to_owned(),
        }
    }

    /// The relayed image `reference` (one of the relaying plugin's own)
    /// names; none for a reference that isn't one.
    pub fn parse(reference: &str) -> Option<Self> {
        let mut parts = reference.trim_start_matches('/').splitn(5, '/');
        let (relay, capability, media_type, plugin, rest) =
            (parts.next()?, parts.next()?, parts.next()?, parts.next()?, parts.next()?);
        if relay != RELAY || [capability, media_type, plugin, rest].iter().any(|s| s.is_empty()) {
            return None;
        }
        Some(Self::new(capability, (media_type != ANY_TYPE).then_some(media_type), plugin, rest))
    }

    /// Its reference among the relaying plugin's images:
    /// `relay/<capability>/<media type, or ->/<plugin>/<reference>`.
    pub fn path(&self) -> String {
        let media_type = self.media_type.as_deref().unwrap_or(ANY_TYPE);
        [RELAY, &self.capability, media_type, &self.plugin, &self.reference].join("/")
    }
}

/// The image `reference` (one of this plugin's own) names, when it's one
/// relayed ([`Relayed`]) under one of `capabilities`, those this plugin
/// relays: read from the plugin that gave it, through the server, as this
/// plugin's approved need of the capability allows, its `Cache-Control` and
/// `ETag` kept. None for any other reference, or one the source hasn't.
pub async fn image(
    reference: &str,
    size: ImageSize,
    capabilities: &[&str],
) -> Result<Option<ImageResponse>, PluginError> {
    let Some(relayed) = Relayed::parse(reference).filter(|r| capabilities.contains(&r.capability.as_str())) else {
        return Ok(None);
    };
    let host = crate::runtime::host().ok_or_else(|| PluginError::Upstream("not registered with a server".into()))?;
    Ok(host.relayed_image(&relayed, size).await?)
}

#[cfg(test)]
mod tests {
    use super::Relayed;

    #[test]
    fn a_relayed_image_is_one_of_the_relayers_own_and_names_where_it_came_from() {
        let served = Relayed::image("lists", "discover", Some("movie"), "films", "plugin-image:poster/1 2.jpg");
        assert_eq!(served, "/api/v1/plugins/lists/images/relay/discover/movie/films/poster/1%202.jpg");
        let relayed = Relayed::parse("relay/discover/movie/films/poster/1 2.jpg").unwrap();
        assert_eq!(relayed, Relayed::new("discover", Some("movie"), "films", "poster/1 2.jpg"));
        assert_eq!(Relayed::parse(&relayed.path()), Some(relayed));

        let own = Relayed::image_ref("discover", Some("movie"), "films", "plugin-image:poster/1 2.jpg");
        assert_eq!(own, "plugin-image:relay/discover/movie/films/poster/1 2.jpg");

        let untyped = Relayed::new("queue", None, "client", "a");
        assert_eq!(untyped.path(), "relay/queue/-/client/a");
        assert_eq!(Relayed::parse(&untyped.path()), Some(untyped));
    }

    #[test]
    fn only_a_plugin_image_is_relayed_and_only_a_relay_reference_parses() {
        for kept in ["https://img.example/2.jpg", "data:image/png;base64,AA=="] {
            assert_eq!(Relayed::image("lists", "discover", None, "films", kept), kept);
        }
        for not in ["poster/1.jpg", "relay/discover/movie/films", "relay/discover//films/a", "other/d/m/p/a"] {
            assert_eq!(Relayed::parse(not), None, "{not}");
        }
    }
}
