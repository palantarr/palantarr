//! The upstream images the live tests run, each pinned by digest (the tag
//! is for reading). `tools/pin-images.sh` moves them to the tags' latest.
//! Only this module makes an [`Image`], so nothing runs one unpinned: one
//! of these, or one [`built`] on [`DEBIAN`].

/// An image, by its tag and digest.
#[derive(Clone, Copy, Debug)]
pub struct Image(&'static str);

impl Image {
    pub fn as_str(self) -> &'static str {
        self.0
    }
}

/// Each image, a constant of its name, and [`ALL`] of them.
macro_rules! images {
    ($($(#[$doc:meta])* $name:ident = $image:literal;)*) => {
        $($(#[$doc])* pub const $name: Image = Image($image);)*
        /// Every image above.
        pub const ALL: &[Image] = &[$($name),*];
    };
}

images! {
    JELLYFIN = "jellyfin/jellyfin:latest@sha256:fea863d0cd9ec445985d9c75fc6ed64e38a1d2766cf0c250a33d553f4fc1b771";
    EMBY = "emby/embyserver:4.10.3.0@sha256:b5c1a00316672f54d91fbc96b8e5376d6a06590ddf728fcb7dd59976bbf8bab5";
    QBITTORRENT = "lscr.io/linuxserver/qbittorrent:latest@sha256:bed7ec2b4268d7a904c864440a78c18ecc53e6b7e054413e9d1c99afb8c7f163";
    SEERR = "ghcr.io/seerr-team/seerr:v3.5.2@sha256:aadee014b40e28cf9aa4928bc9d1183a6eb08f8c44d543cddc9efdcb16549be2";
    RADARR = "lscr.io/linuxserver/radarr:latest@sha256:77dff080a4596fc5d13ed3af0753aa34747d7b600b8d7b831b6f5bb9e1cbeb9b";
    FFMPEG = "linuxserver/ffmpeg:latest@sha256:6570e68912d840b3923fc9e9e396af4b88199a19dad44b53ff117d80a90babf5";
    BAZARR = "lscr.io/linuxserver/bazarr:latest@sha256:77e30b8d0b2c2c5e23b011bb14b37ca590f17627bf2f0b4852323a3e6acd3ec6";
    COMICARR = "ghcr.io/frankieramirez/comicarr:latest@sha256:7980586699c96dc5802dac2cfada89c85081f0b054780754d3fd09d7072b10d7";
    GRIMMORY = "ghcr.io/grimmory-tools/grimmory:latest@sha256:678d8e8af92f3587d4cfae28ffbe44854105ea56fed6b9590fc56b454f512585";
    ROMM = "rommapp/romm:latest@sha256:8677fb7b81b1d3db20b849e989a1dadc2a11159e51eb34a2acdcb01102274edf";
    SONARR = "lscr.io/linuxserver/sonarr:latest@sha256:5c943771636f8f13b833efc0eae81b9373737435a262503a29157842c052ed0b";
    LIDARR = "lscr.io/linuxserver/lidarr:latest@sha256:3f8b3852b29be71c5cc3d070350d9993931323c96d0fadfbc64235794b3fc1af";
    CHAPTARR = "robertlordhood/chaptarr:latest@sha256:bacb27cc04abe1900412df45ad5ad4e392368fe3e783012824b2ad768c72daa1";
    PROWLARR = "lscr.io/linuxserver/prowlarr:latest@sha256:5411875d60114c4cedeb0a681b531da790b22e1901d7b15563a742dccea6e628";
    KOMGA = "gotson/komga:latest@sha256:e4198a0d529d2be70bee5012484538154897c2d3071043b133bdaeacb806444e";
    KAVITA = "jvmilazz0/kavita:latest@sha256:31181a32f0dda73cae68721867028a7253d57881b58bea5754cd9e578e75421a";
    K3S = "rancher/k3s:latest@sha256:5e0707cfd1239b358ef73f3254bc3eadc027dd30cd5ec6ca41e29e47652a1b8c";
    AUDIOBOOKSHELF = "ghcr.io/advplyr/audiobookshelf:latest@sha256:60064c23f32fd9099fd39e82c5132c51701d1221135bbca04cd099b589e1edc3";
    NAVIDROME = "deluan/navidrome:latest@sha256:9e53a54af883627d7c4ca54a7a11c804e4b89844544eb715656fa93badce0ce4";
    NODE_EXPORTER = "prom/node-exporter:latest@sha256:7296504d4ada44b7d7ab4431e27e9f9900d8488f8d55842f4b12ae2704e16dfe";
    PROMETHEUS = "prom/prometheus:latest@sha256:e04987641b57704f408e31f6373ba4138ecf27cb4a165d24aabb6c38fddd0f06";
    METUBE = "ghcr.io/alexta69/metube:latest@sha256:c423654da5b9d29b02a8092713607b906d63d17fd7e0a2f52228218a0d3e2a7b";
    PAPERLESS = "ghcr.io/paperless-ngx/paperless-ngx:latest@sha256:8508853b8a0f8394074260957d0be186c8c64f346973b24a7583de4580f306b9";
    SUWAYOMI = "ghcr.io/suwayomi/suwayomi-server:stable@sha256:7e25953e143c890417d1e69426281c6e8e470cca208b1cbdca684e8236c2bb13";
    NGINX = "nginx:alpine@sha256:fb4658584bd9a916ffb6f6e365f97c25cfdb2923801f551ea08356e695f14ff7";
    MARIADB = "mariadb:11.4@sha256:221c31c85c2243416cd7067326bc803694243bcf1d1edd3e655bee3e3124a476";
    DIND = "docker:dind@sha256:788c403e819858c41171119a6fa32ac79431d3ea5b50596a9712a5a7db5a1679";
    REDIS = "redis:7-alpine@sha256:7f7d30b7fdd09467bac58198a1f166dd69789d348d4fe859cccb20e0cf287fbe";
    BUSYBOX = "busybox:1.36@sha256:410cc112a49bb59a661cb2431b15e16dcbd55145e7f0760233e785b8a9630f90";
    SABNZBD = "lscr.io/linuxserver/sabnzbd:latest@sha256:a3f7aef32b8c534b85ebe4880423c2c9d783f0b23be8402c6c9593779bf44b52";
    HTTPD = "httpd:2.4@sha256:1d8c9f08f254f0c26dd44956602919754ee47cc82290f6ab57ea8b89ee9490fc";
    SAMBA = "dperson/samba:latest@sha256:66088b78a19810dd1457a8f39340e95e663c728083efa5fe7dc0d40b2478e869";
    SFTP = "atmoz/sftp:alpine@sha256:cf3fbb95fb4577657af5962164a3dc020df68d56ad416014f5b9fafdec62dbb3";
    VERSITYGW = "versity/versitygw:latest@sha256:6c597c8e9f7aa4ea25ebc1c414349949d1b385a08eac84705e1ec2a876bb8158";
    /// The base of the images [`built`] here.
    DEBIAN = "debian:trixie-slim@sha256:8aa5a7bf5a1955bddbe7d74fcdd0b91ab30e74362a8b73af672b0481b35b44a0";
}

/// The image `dir`'s Dockerfile builds on [`DEBIAN`] (its `BASE`), by its
/// id: what no upstream image does, from the base's own archive.
pub fn built(dir: &std::path::Path) -> Image {
    let out = std::process::Command::new("docker")
        .args(["build", "-q", "--build-arg", &format!("BASE={}", DEBIAN.as_str())])
        .arg(dir)
        .output()
        .expect("failed to invoke docker; is Docker Desktop running?");
    assert!(out.status.success(), "docker build {} failed:\n{}", dir.display(), String::from_utf8_lossy(&out.stderr));
    Image(String::from_utf8_lossy(&out.stdout).trim().to_owned().leak())
}

#[cfg(test)]
mod tests {
    #[test]
    fn every_image_is_pinned_by_digest() {
        for image in super::ALL.iter().map(|i| i.as_str()) {
            let (name, digest) = image.split_once("@sha256:").unwrap_or_else(|| panic!("{image} has no digest"));
            assert!(name.contains(':'), "{image} names no tag beside its digest");
            assert!(digest.len() == 64 && digest.bytes().all(|b| b.is_ascii_hexdigit()), "{image}");
        }
    }
}
