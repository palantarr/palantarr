//! The UI's types read back what they write.

use palantarr_api::{BrandingView, LogoAnimation};

#[test]
fn branding_round_trips() {
    let b = BrandingView {
        app_name: "My Media".into(),
        has_custom_logo: true,
        logo_url: Some("/api/v1/branding/logo?v=1".into()),
        logo_animation: LogoAnimation::Off,
        stored_logo_animation: LogoAnimation::Always,
        default_theme: Some("custom-theme:dusk".into()),
        app_name_locked: false,
        logo_locked: false,
    };
    let back: BrandingView = serde_json::from_value(serde_json::to_value(&b).unwrap()).unwrap();
    assert_eq!(back, b);
}
